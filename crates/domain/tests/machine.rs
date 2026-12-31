use domain::machine::MachineInput;

fn input(name: &str, note: &str) -> MachineInput {
    MachineInput {
        name: name.to_owned(),
        note: note.to_owned(),
    }
}

#[test]
fn validates_machine_name_and_note() {
    for (input, field, code) in [
        (input("", ""), "name", "required"),
        (input(&"a".repeat(81), ""), "name", "too_long"),
        (input("a\0b", ""), "name", "invalid_format"),
        (input("Machine", &"a".repeat(501)), "note", "too_long"),
    ] {
        let errors = input
            .validate()
            .err()
            .expect("input should fail validation");
        assert_eq!((errors[0].field, errors[0].code), (field, code));
    }
    assert!(input("Machine", "").validate().is_ok());
}

#[test]
fn trims_machine_name() {
    let machine = input("  machine one  ", "note").validate().unwrap();
    assert_eq!(machine.name(), "machine one");
}
