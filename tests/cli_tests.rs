use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;

#[test]
fn cli_help_and_mock_read_commands_work() {
    Command::cargo_bin("dashctl")
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("DoorDash"));

    Command::cargo_bin("dashctl")
        .unwrap()
        .args(["--mock", "--json", "search", "burger"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Example Burger Co."));

    Command::cargo_bin("dashctl")
        .unwrap()
        .args(["--mock", "menu", "1001", "--search", "Chicken"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Crispy Chicken Sandwich"));

    Command::cargo_bin("dashctl")
        .unwrap()
        .args(["--mock", "orders", "history"])
        .assert()
        .success()
        .stdout(predicate::str::contains("order-prev-001"));

    Command::cargo_bin("doordash")
        .unwrap()
        .args(["--mock", "--json", "search", "pizza"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Napoli Wood-Fired Pizza"));
}

#[test]
fn cli_checkout_never_places_order_non_interactively() {
    Command::cargo_bin("dashctl")
        .unwrap()
        .args(["--mock", "--json", "checkout"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Interactive terminal confirmation is required",
        ));
}

#[test]
fn cli_config_init_and_show_use_isolated_path() {
    let dir = tempdir().unwrap();
    let cfg_path = dir.path().join("config.toml");

    Command::cargo_bin("dashctl")
        .unwrap()
        .args(["--config", cfg_path.to_str().unwrap(), "config", "init"])
        .assert()
        .success();
    assert!(cfg_path.exists());

    Command::cargo_bin("dashctl")
        .unwrap()
        .args([
            "--config",
            cfg_path.to_str().unwrap(),
            "--json",
            "config",
            "show",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("web-graphql"));
}
