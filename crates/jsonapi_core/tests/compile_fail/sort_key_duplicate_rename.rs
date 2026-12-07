use jsonapi_core::SortKey;

#[derive(SortKey)]
enum Bad {
    #[sort(rename = "first")]
    #[sort(rename = "second")]
    A,
}

fn main() {}
