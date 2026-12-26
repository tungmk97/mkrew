//! Ctrl+C in a session of a daemon started as the clients start it (`spawn::detach`), whose
//! process group would otherwise make every child ignore it.

use super::*;

#[test]
fn ctrl_c_reaches_a_program_in_a_session_of_a_detached_daemon() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipped: needs Node");
        return;
    }
    let env = Env::new();
    let repo = env.repo();
    // The marks are built here, so the echo of the typed line never holds them.
    std::fs::write(
        repo.join("wait.js"),
        "process.on('SIGINT', () => { console.log('got-' + 'sigint'); process.exit(0); });\n\
         setInterval(() => {}, 1000);\n\
         console.log('wait-' + 'ready');\n",
    )
    .unwrap();
    let mut command = env.command(&[]);
    mkrew_daemon::spawn::detach(&mut command);
    let (_daemon, mut client) = env.connect(Daemon(command.spawn().unwrap()));
    let project = client.add_project(&repo);
    let spawned: SessionSpawnResult = client
        .call(Request::SessionSpawn(SessionSpawnParams {
            project_id: project.id,
            agent_profile: Some("shell".into()),
            kind: SessionKind::Shell,
            tab_id: None,
            title: None,
            cols: 120,
            rows: 30,
        }))
        .into_result()
        .unwrap();
    let id = spawned.session_id;
    client
        .attach(id)
        .into_result::<SessionAttachResult>()
        .unwrap();
    client
        .input(id, b"node wait.js\r")
        .into_result::<()>()
        .unwrap();
    client.wait_output(id, "wait-ready");
    client.input(id, b"\x03").into_result::<()>().unwrap();
    client.wait_output(id, "got-sigint");
    client.stop();
}
