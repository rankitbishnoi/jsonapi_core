use jsonapi_core::SortKey;

#[derive(SortKey)]
enum Bad {
    Title(u8),
}

fn main() {}
