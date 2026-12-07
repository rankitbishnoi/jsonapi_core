use jsonapi_core::SortKey;

#[derive(SortKey)]
#[sort(rename = "x")]
enum Bad {
    Title,
}

fn main() {}
