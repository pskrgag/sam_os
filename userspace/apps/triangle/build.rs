fn main() {
    ridl::generate_client("../../idls/display.ridl", "display.rs").unwrap();
    ridl::generate_client("../../idls/nameserver.ridl", "nameserver.rs").unwrap();
}
