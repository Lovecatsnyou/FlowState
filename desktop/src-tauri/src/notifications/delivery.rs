use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Runtime};
#[cfg(not(target_os = "linux"))]
use tauri_plugin_notification::{NotificationExt, PermissionState};

use super::Error;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    #[cfg(target_os = "linux")]
    Available,
    #[cfg(not(target_os = "linux"))]
    SystemManaged,
    #[cfg(not(target_os = "linux"))]
    Denied,
    Unavailable,
}

impl Status {
    pub(super) fn ready(self) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Available => true,
            #[cfg(not(target_os = "linux"))]
            Self::SystemManaged => true,
            _ => false,
        }
    }
}

#[derive(Default)]
pub(crate) struct Delivery {
    test_at: Mutex<Option<Instant>>,
    #[cfg(target_os = "linux")]
    bus: Mutex<Option<zbus::Connection>>,
    #[cfg(target_os = "linux")]
    recent: Mutex<Vec<Delivered>>,
}

#[cfg(target_os = "linux")]
struct Delivered {
    revision: i64,
    id: u32,
    service: String,
    client: String,
}

#[cfg(target_os = "linux")]
const LINUX_SERVICE: &str = "org.freedesktop.Notifications";

impl Delivery {
    pub(crate) fn status<R: Runtime>(&self, app: &AppHandle<R>) -> Status {
        #[cfg(target_os = "linux")]
        {
            let _ = app;
            self.on_linux_bus(|connection| async move {
                let proxy = linux_proxy(&connection, LINUX_SERVICE).await?;
                proxy
                    .call::<_, _, (String, String, String, String)>("GetServerInformation", &())
                    .await
            })
            .map_or(Status::Unavailable, |_| Status::Available)
        }
        #[cfg(not(target_os = "linux"))]
        {
            match app.notification().permission_state() {
                Ok(
                    PermissionState::Granted
                    | PermissionState::Prompt
                    | PermissionState::PromptWithRationale,
                ) => Status::SystemManaged,
                Ok(PermissionState::Denied) => Status::Denied,
                Err(_) => Status::Unavailable,
            }
        }
    }

    pub(super) fn send<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        title: &str,
        body: &str,
        profile_revision: Option<i64>,
    ) -> Result<(), Error> {
        #[cfg(target_os = "linux")]
        {
            let _ = app;
            let body = body
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            let (id, service, client) = self.on_linux_bus(move |connection| async move {
                let service = zbus::fdo::DBusProxy::new(&connection)
                    .await?
                    .get_name_owner(zbus::names::BusName::try_from(LINUX_SERVICE)?)
                    .await?
                    .to_string();
                let client = connection.unique_name().map(ToString::to_string);
                let proxy = linux_proxy(&connection, &service).await?;
                let id = proxy
                    .call::<_, _, u32>(
                        "Notify",
                        &(
                            "FlowState",
                            0_u32,
                            "",
                            title,
                            body,
                            Vec::<String>::new(),
                            std::collections::HashMap::<String, zbus::Variant<'_>>::new(),
                            -1_i32,
                        ),
                    )
                    .await?;
                Ok((id, service, client))
            })?;
            if let (Some(revision), Some(client)) = (profile_revision, client)
                && let Ok(mut recent) = self.recent.lock()
            {
                if recent.len() >= 16 {
                    recent.remove(0);
                }
                recent.push(Delivered {
                    revision,
                    id,
                    service,
                    client,
                });
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = profile_revision;
            app.notification()
                .builder()
                .title(title)
                .body(body)
                .show()
                .map_err(|_| Error::Unavailable)?;
        }
        Ok(())
    }

    pub(super) fn observe_profile(&self, revision: i64) {
        #[cfg(not(target_os = "linux"))]
        let _ = revision;
        #[cfg(target_os = "linux")]
        {
            let close = if let Ok(mut recent) = self.recent.lock() {
                let (keep, close): (Vec<_>, Vec<_>) = std::mem::take(&mut *recent)
                    .into_iter()
                    .partition(|message| message.revision == revision);
                *recent = keep;
                close
            } else {
                return;
            };
            if !close.is_empty() {
                let _ = self.on_linux_bus(move |connection| async move {
                    let Some(client) = connection.unique_name() else {
                        return Ok(());
                    };
                    for message in close
                        .into_iter()
                        .filter(|message| message.client == client.as_str())
                    {
                        // A restarted daemon may have reused numeric IDs. Address the service
                        // instance that accepted this message on the original connection.
                        if let Ok(proxy) = linux_proxy(&connection, &message.service).await {
                            let _ = proxy
                                .call::<_, _, ()>("CloseNotification", &(message.id,))
                                .await;
                        }
                    }
                    Ok(())
                });
            }
        }
    }

    pub(crate) fn test<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), Error> {
        let mut last = self.test_at.try_lock().map_err(|_| Error::Busy)?;
        if last.is_some_and(|time| time.elapsed() < Duration::from_secs(3)) {
            return Err(Error::Busy);
        }
        *last = Some(Instant::now());
        if !self.status(app).ready() {
            return Err(Error::Unavailable);
        }
        self.send(app, "FlowState", "Тестовое уведомление", None)
    }

    #[cfg(target_os = "linux")]
    fn on_linux_bus<T, F>(&self, action: impl FnOnce(zbus::Connection) -> F) -> Result<T, Error>
    where
        F: std::future::Future<Output = zbus::Result<T>>,
    {
        let connection = self.bus.lock().map_err(|_| Error::Unavailable)?.clone();
        tauri::async_runtime::block_on(async {
            let result = tokio::time::timeout(Duration::from_secs(1), async {
                let connection = match connection {
                    Some(connection) => connection,
                    None => {
                        let connection = zbus::Connection::session().await?;
                        if let Ok(mut bus) = self.bus.lock() {
                            *bus = Some(connection.clone());
                        }
                        connection
                    }
                };
                action(connection).await
            })
            .await;
            match result {
                Ok(Ok(response)) => Ok(response),
                _ => {
                    if let Ok(mut bus) = self.bus.lock() {
                        *bus = None;
                    }
                    Err(Error::Unavailable)
                }
            }
        })
    }
}

#[cfg(target_os = "linux")]
async fn linux_proxy<'a>(
    connection: &'a zbus::Connection,
    service: &'a str,
) -> zbus::Result<zbus::Proxy<'a>> {
    zbus::Proxy::new(
        connection,
        service,
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await
}
