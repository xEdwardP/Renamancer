#![cfg(windows)]

use renombrador_core::{
    application::{
        PreviewRequest, Revision, Status,
        apply::{self, Batch, BatchStatus},
        calculate_preview,
    },
    domain::{
        order::Sort,
        rules::{EditRule, Extension, RuleConfig},
    },
    infrastructure::{
        folder::{NativeBatch, NativeFolder, NativeSelection},
        journal::LockedJournal,
        selection::read_selection,
    },
};
use std::fs;

#[test]
fn episode_renames_1_12_and_120_files_and_preserves_their_contents() {
    let data = tempfile::tempdir().unwrap();
    let mut journal = LockedJournal::acquire(data.path()).unwrap().unwrap();
    let request = PreviewRequest {
        revision: Revision {
            selection_revision: 1,
            edit_revision: 1,
        },
        config: EditRule::Episode {
            rule: RuleConfig::default(),
            extension: Extension::Keep,
        },
        sort: Sort::default(),
        excluded_ids: vec![],
        manual_names: vec![],
        draft_file_id: None,
    };

    for count in [1, 12, 120] {
        let files = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (1..=count)
            .map(|episode| {
                let path = files.path().join(format!("video.{episode}.mp4"));
                fs::write(&path, format!("episode {episode}")).unwrap();
                path
            })
            .collect();
        let selection = NativeSelection::capture(read_selection(&paths).unwrap()).unwrap();
        let plan = apply::projection(
            &calculate_preview(
                &selection.files,
                &request,
                &mut NativeFolder::new(&selection),
                &|| true,
            ),
            &selection.files,
        );
        assert_eq!(plan.len(), count);
        for (episode, row) in (1..=count).zip(&plan) {
            assert_eq!(row.status, Some(Status::Ready));
            assert_eq!(
                row.proposed.as_deref(),
                Some(format!("S01E{episode:02}.mp4").as_str())
            );
            assert_eq!(
                fs::read_to_string(&paths[episode - 1]).unwrap(),
                format!("episode {episode}")
            );
        }

        let folder = NativeBatch::reopen(&selection.location()).unwrap();
        let batch = Batch::prepare(
            selection.location(),
            &plan,
            &selection.identities(),
            &folder,
        )
        .unwrap();
        journal.publish(&batch).unwrap();
        let outcome = apply::execute(&batch, &mut journal, &folder);
        assert_eq!(
            outcome.report.batch_status,
            BatchStatus::Applied,
            "{outcome:?}"
        );
        assert!(outcome.cleanup_issue.is_none());
        assert!(journal.load().unwrap().is_none());
        assert_eq!(fs::read_dir(files.path()).unwrap().count(), count);
        for episode in 1..=count {
            assert!(!paths[episode - 1].exists());
            let target = files.path().join(format!("S01E{episode:02}.mp4"));
            assert_eq!(
                fs::read_to_string(target).unwrap(),
                format!("episode {episode}")
            );
        }
    }
}
