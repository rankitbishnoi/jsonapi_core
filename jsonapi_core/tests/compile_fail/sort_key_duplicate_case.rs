use jsonapi_core::SortKey;

#[derive(SortKey)]
#[sort(case = "camelCase", case = "snake_case")]
enum Bad {
    CreatedAt,
}

fn main() {}
