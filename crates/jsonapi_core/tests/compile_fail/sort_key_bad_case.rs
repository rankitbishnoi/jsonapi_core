use jsonapi_core::SortKey;

#[derive(SortKey)]
#[sort(case = "SHOUTING")]
enum Bad {
    Title,
}

fn main() {}
