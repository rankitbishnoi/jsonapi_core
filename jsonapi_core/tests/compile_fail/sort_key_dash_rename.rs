use jsonapi_core::SortKey;

#[derive(SortKey)]
enum Bad {
    #[sort(rename = "-x")]
    A,
}

fn main() {}
