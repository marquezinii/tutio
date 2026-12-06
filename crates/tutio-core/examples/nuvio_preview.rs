//! Dry run of "Import from Nuvio" on this machine: reads Nuvio's local data and merges it
//! into a throwaway in-memory database. Prints counts only, never URLs or tokens.
use tutio_core::Store;

fn main() {
    let Some(dir) = tutio_core::import::nuvio_data_dir() else {
        println!("Nuvio is not installed here");
        return;
    };
    let people = match tutio_core::import::read_nuvio(&dir) {
        Ok(p) => p,
        Err(e) => return println!("error: {e}"),
    };
    let store = Store::open_in_memory().expect("in-memory db");
    for (i, person) in people.iter().enumerate() {
        println!("{:?}", person.preview());
        let id = if i == 0 {
            1
        } else {
            store
                .create_profile(&person.data.name, "#8CA0C8", None)
                .unwrap()
                .id
        };
        let counts = store.merge_profile_data(id, &person.data).unwrap();
        let cw = store.continue_watching(id, 20).unwrap();
        println!(
            "  merged {counts:?}; continue watching now shows {} title(s)",
            cw.len()
        );
    }
    println!("profiles: {}", store.profiles().unwrap().len());
}
