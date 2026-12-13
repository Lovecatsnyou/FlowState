use std::{
    path::Path,
    sync::{Condvar, Mutex},
    time::Duration,
};

use tauri::{AppHandle, Manager, Runtime};

use super::{
    Error,
    delivery::Delivery,
    model::{Model, Moment},
    reminders,
};

#[derive(Default)]
pub(crate) struct Worker {
    model: Mutex<Option<Model>>,
    signal: Mutex<bool>,
    awake: Condvar,
}

impl Worker {
    pub(crate) fn update(&self, path: &Path, model: Model) -> Result<(), Error> {
        model.validate(path)?;
        *self.model.lock().map_err(|_| Error::Storage)? = Some(model);
        self.wake();
        Ok(())
    }

    pub(crate) fn wake(&self) {
        if let Ok(mut signal) = self.signal.lock() {
            *signal = true;
            self.awake.notify_one();
        }
    }

    pub(crate) fn run<R: Runtime>(&self, path: &Path, app: &AppHandle<R>, delivery: &Delivery) {
        loop {
            let Ok(signal) = self.signal.lock() else {
                return;
            };
            let Ok((mut signal, _)) =
                self.awake
                    .wait_timeout_while(signal, Duration::from_secs(15), |pending| !*pending)
            else {
                return;
            };
            *signal = false;
            drop(signal);
            self.tick(path, app, delivery);
        }
    }

    fn tick<R: Runtime>(&self, path: &Path, app: &AppHandle<R>, delivery: &Delivery) {
        let Ok((revision, enabled)) = reminders::configuration(path) else {
            return;
        };
        delivery.observe_profile(revision);
        if !enabled || !delivery.status(app).ready() {
            return;
        }
        let Some(time) = Moment::now() else {
            return;
        };
        let model = self.model.lock().ok().and_then(|model| model.clone());
        let Ok(batch) = reminders::reserve(path, time, model.as_ref()) else {
            return;
        };
        for message in &batch.messages {
            let Some(now) = Moment::now() else {
                return;
            };
            let result = batch.handoff(path, now, message, || {
                delivery.send(
                    app,
                    message.title,
                    &message.body,
                    Some(batch.profile_revision()),
                )
            });
            if result.is_err() {
                break;
            }
        }
    }
}

pub(crate) fn start<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        let path = app
            .state::<crate::commands::database_status::DatabaseState>()
            .ready_data_dir()
            .await;
        let Some(path) = path else {
            return;
        };
        if std::thread::Builder::new()
            .name("flowstate-notifications".into())
            .spawn(move || {
                app.state::<Worker>()
                    .run(&path, &app, &app.state::<Delivery>());
            })
            .is_err()
        {
            eprintln!("Failed to start the notification worker");
        }
    });
}
