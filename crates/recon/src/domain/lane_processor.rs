use common_enums::ProcessorMode;
use recon_env::logging;
use tokio::sync::watch;

use crate::domain::lane_processor::{
    lane_scheduler::LaneScheduler,
    lane_work::{process_pending_input, LaneWork},
    processor_settings::{ProcessorActivity, ProcessorSwitches},
};

pub mod lane;
pub mod lane_queue;
pub mod lane_scheduler;
pub mod lane_work;
pub mod processor_settings;

pub async fn run_processor<Work: LaneWork>(
    work: Work,
    mut switches: ProcessorSwitches,
    activity: watch::Sender<ProcessorActivity<Work::ProcessorLane>>,
) {
    let processor_type = Work::PROCESSOR_TYPE;
    logging::info!("{processor_type} processor task started");

    loop {
        if !switches.is_running() {
            logging::info!("{processor_type} processor is stopped, waiting for status change...");
            if switches.wait_for_settings_change().await.is_err() {
                logging::error!("{processor_type} processor channel closed, exiting");
                break;
            }
            continue;
        }

        match switches.current().processing_mode {
            ProcessorMode::Global => {
                process_oldest_pending_input_of_any_lane(&work, &mut switches).await;
            }
            ProcessorMode::Lanes => {
                logging::info!("{processor_type} processor is running in lanes mode");
                LaneScheduler::new(work.clone(), switches.clone(), activity.clone())
                    .run_while_lanes_are_enabled()
                    .await;
            }
        }
    }

    logging::info!("{processor_type} processor task exiting");
}

async fn pause_until_settings_change(switches: &mut ProcessorSwitches) {
    let idle_poll_interval = switches.current().idle_poll_interval;

    tokio::select! {
        () = tokio::time::sleep(idle_poll_interval) => {}
        Ok(()) = switches.wait_for_settings_change() => {}
    }
}

async fn process_oldest_pending_input_of_any_lane<Work: LaneWork>(
    work: &Work,
    switches: &mut ProcessorSwitches,
) {
    let processor_type = Work::PROCESSOR_TYPE;

    match work.find_oldest_pending_input_of_any_lane().await {
        Ok(Some(pending_input)) => {
            if let Err(error) = process_pending_input(work, pending_input).await {
                logging::error!(
                    "{processor_type} processor failed to process the oldest pending input: {error:?}"
                );
            }
        }
        Ok(None) => {
            logging::info!("{processor_type} processor found no pending input, pausing");
            pause_until_settings_change(switches).await;
        }
        Err(error) => {
            logging::error!(
                "{processor_type} processor failed to find the oldest pending input: {error:?}"
            );
            pause_until_settings_change(switches).await;
        }
    }
}
