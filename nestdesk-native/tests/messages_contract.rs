use nestdesk_native::messages;
use nestdesk_native::settings;

use messages::{Command, CommandPayload, Effect, Event, WindowEvent, WorkerEvent, WorkerResult};

#[test]
fn window_event_serialization_freezes_variant_and_field_order() {
    let event = Event::Window(WindowEvent::Resized {
        target: messages::WindowTarget::Desktop,
        width: 800,
        height: 600,
    });
    assert_eq!(
        serde_json::to_string(&event).unwrap(),
        r#"{"Window":{"Resized":{"target":"Desktop","width":800,"height":600}}}"#
    );

    let moved = Event::Window(WindowEvent::Moved {
        target: messages::WindowTarget::Dock,
        placement: messages::WindowPlacement {
            x: -10,
            y: 20,
            width: 300,
            height: 80,
        },
    });
    assert_eq!(
        serde_json::to_string(&moved).unwrap(),
        r#"{"Window":{"Moved":{"target":"Dock","placement":{"x":-10,"y":20,"width":300,"height":80}}}}"#
    );
    assert_eq!(
        serde_json::to_string(&Event::Window(WindowEvent::DpiChanged {
            target: messages::WindowTarget::Desktop,
            dpi: 144,
        }))
        .unwrap(),
        r#"{"Window":{"DpiChanged":{"target":"Desktop","dpi":144}}}"#
    );
}

#[test]
fn command_serialization_freezes_request_id_before_payload() {
    let command = Command {
        request_id: 7,
        payload: CommandPayload::Ingest {
            paths: vec!["C:/tmp/a.txt".into()],
        },
    };
    assert_eq!(
        serde_json::to_string(&command).unwrap(),
        r#"{"request_id":7,"payload":{"Ingest":{"paths":["C:/tmp/a.txt"]}}}"#
    );
}

#[test]
fn worker_and_effect_serialization_use_external_variant_tags() {
    let event = WorkerEvent {
        request_id: 9,
        result: Ok(WorkerResult::NoteSaved),
    };
    assert_eq!(
        serde_json::to_string(&event).unwrap(),
        r#"{"request_id":9,"result":{"Ok":"NoteSaved"}}"#
    );
    assert_eq!(
        serde_json::to_string(&Effect::SaveNote("hello".into())).unwrap(),
        r#"{"SaveNote":"hello"}"#
    );
}

#[test]
fn every_command_payload_variant_is_serializable() {
    let payloads = vec![
        CommandPayload::Snapshot,
        CommandPayload::Ingest { paths: vec![] },
        CommandPayload::PreviewIngest { paths: vec![] },
        CommandPayload::PreviewDesktop,
        CommandPayload::PreviewDownloads,
        CommandPayload::CollectDesktop,
        CommandPayload::UndoLast,
        CommandPayload::UndoAll,
        CommandPayload::UndoBatches { batches: vec![] },
        CommandPayload::DeskItems,
        CommandPayload::SuggestPlan { threshold: 3 },
        CommandPayload::ExportYaml,
        CommandPayload::ImportYaml { text: "[]".into() },
        CommandPayload::SaveSettings {
            settings: settings::settings_defaults(),
        },
        CommandPayload::SetCustomWallpaper {
            path: "C:/wallpaper.png".into(),
        },
        CommandPayload::ListBatches,
        CommandPayload::FindDuplicates,
        CommandPayload::ArchiveDuplicates {
            shas: vec![],
            keep_newest: true,
        },
        CommandPayload::ScanDisk {
            root: std::path::PathBuf::from("C:/"),
            max_nodes: 10,
            max_ms: 20,
        },
        CommandPayload::FetchRadar,
        CommandPayload::ClearRadar,
        CommandPayload::RadarToTodo {
            title: "t".into(),
            link: "https://example.invalid".into(),
        },
        CommandPayload::ClassifyAi { files: vec![] },
        CommandPayload::ApplyAi {
            suggestions: vec![],
        },
        CommandPayload::WeeklyReport,
        CommandPayload::WatchTick,
        CommandPayload::SaveNote {
            text: "note".into(),
        },
        CommandPayload::SaveTodos { todos: vec![] },
        CommandPayload::SetAutostart { enabled: true },
        CommandPayload::SetContextMenu { enabled: false },
        CommandPayload::ExportBundle {
            destination: std::path::PathBuf::from("out"),
        },
        CommandPayload::ImportBundle {
            source: std::path::PathBuf::from("in"),
        },
        CommandPayload::Shutdown,
    ];
    assert_eq!(payloads.len(), 33);
    for payload in payloads {
        let json = serde_json::to_string(&payload).expect("command payload must serialize");
        assert!(!json.is_empty());
    }
}
