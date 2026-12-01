//! `fs.read_bytes` (ADR 0122): chunks of a project file, its path checks and the cap.

use super::*;

fn bytes(project_id: Ulid, task: Option<Ulid>, path: &str, offset: u64, len: u32) -> Request {
    Request::FsReadBytes(FsReadBytesParams {
        project_id,
        worktree_task_id: task,
        path: path.into(),
        offset,
        len,
    })
}

#[test]
fn a_file_reads_back_in_chunks_and_bad_reads_are_refused() {
    let env = Env::new();
    let repo = env.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    let image: Vec<u8> = (0..=255u8).cycle().take(3 * 1000 + 7).collect();
    std::fs::create_dir(repo.join("img")).unwrap();
    std::fs::write(repo.join("img/a.png"), &image).unwrap();
    let (_daemon, mut client) = env.start();
    let id = client.add_project(&repo).id;

    let mut got = Vec::new();
    let mut version = None;
    loop {
        let chunk: FsBytes = client
            .call(bytes(id, None, "img/a.png", got.len() as u64, 1000))
            .into_result()
            .unwrap();
        assert_eq!(version.get_or_insert(chunk.version.clone()), &chunk.version);
        assert_eq!(chunk.size, image.len() as u64);
        if chunk.data.is_empty() {
            break;
        }
        got.extend(chunk.data);
    }
    assert_eq!(got, image);

    let over = bytes(id, None, "img/a.png", 0, FS_READ_BYTES_MAX + 1);
    assert_eq!(error_code(client.call(over)), ErrorCode::InvalidRequest);
    let escape = bytes(id, None, "../x", 0, 8);
    assert_eq!(error_code(client.call(escape)), ErrorCode::InvalidRequest);
    let git_dir = bytes(id, None, ".git/HEAD", 0, 8);
    assert_eq!(error_code(client.call(git_dir)), ErrorCode::InvalidRequest);
    let gone = bytes(id, None, "img/gone.png", 0, 8);
    assert_eq!(error_code(client.call(gone)), ErrorCode::NotFound);
    client.stop();
}

#[test]
fn a_worktree_file_and_an_absolute_note_read_too() {
    let env = Env::new();
    let scenario = env.dir.path().join("worktree.toml");
    std::fs::write(&scenario, "[[step]]\naction = \"ask\"\n").unwrap();
    env.write_fake_profile_as("wt", &format!("['--scenario', '{}']", scenario.display()));
    let repo = env.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("core.autocrlf", "false"),
        ("user.name", "t"),
        ("user.email", "t@t"),
        ("commit.gpgsign", "false"),
    ] {
        git(&repo, &["config", key, value]);
    }
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "one"]);
    let notes = env.dir.path().join("notes");
    env.set_notes_folder(&notes.to_string_lossy().replace('\\', "/"));
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let create = Request::TaskCreate(TaskCreateParams {
        project_id: project.id,
        title: "Bytes".into(),
        prompt: String::new(),
        agent_profile: Some("wt".into()),
        position: None,
        worktree: true,
    });
    let task: Task = client.call(create).into_result().unwrap();
    let run: SessionSpawnResult = client.call(run_task(task.id)).into_result().unwrap();
    client.wait_state(run.session_id, SessionState::NeedsInput);
    let task = wait_task(&mut client, task.id, |t| t.worktree_path.is_some());
    let png = [0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    std::fs::write(
        PathBuf::from(task.worktree_path.unwrap()).join("made.png"),
        png,
    )
    .unwrap();
    let read: FsBytes = client
        .call(bytes(project.id, Some(task.id), "made.png", 0, 8))
        .into_result()
        .unwrap();
    assert_eq!(read.data, png);
    assert_eq!(
        error_code(client.call(bytes(project.id, None, "made.png", 0, 8))),
        ErrorCode::NotFound
    );

    let new_note = Request::FsNewNote(FsNewNoteParams {
        project_id: project.id,
        worktree_task_id: None,
    });
    let made: FsCreated = client.call(new_note).into_result().unwrap();
    let on_disk = std::fs::metadata(notes.join(made.path.rsplit('/').next().unwrap()))
        .unwrap()
        .len();
    let note: FsBytes = client
        .call(bytes(project.id, None, &made.path, 0, 0))
        .into_result()
        .unwrap();
    assert_eq!((note.size, note.data.len()), (on_disk, 0));
    client.stop();
}
