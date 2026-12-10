use app_config_manager::catalog::runner::run;
use std::time::{Duration, Instant};

#[tokio::test]
async fn missing_command_is_an_error() {
    assert!(
        run(
            "/nonexistent/app-config-manager-command",
            &[],
            Duration::from_secs(1),
            1024
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn arguments_are_not_shell_interpolated() {
    assert_eq!(
        run(
            "/usr/bin/printf",
            &["%s", "$(touch never);literal"],
            Duration::from_secs(1),
            1024
        )
        .await
        .unwrap(),
        "$(touch never);literal"
    );
}

#[tokio::test]
async fn hung_command_times_out() {
    let start = Instant::now();
    let result = run("/usr/bin/sleep", &["10"], Duration::from_millis(60), 1024).await;
    assert!(result.unwrap_err().contains("Таймаут"));
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn excessive_output_and_failed_exit_are_errors() {
    assert!(
        run("/usr/bin/printf", &["123456789"], Duration::from_secs(1), 4)
            .await
            .unwrap_err()
            .contains("лимит")
    );
    assert!(
        run("/usr/bin/false", &[], Duration::from_secs(1), 1024)
            .await
            .is_err()
    );
}
