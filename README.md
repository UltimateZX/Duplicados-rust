# duplicados-rust

`duplicados-rust` is a command-line tool written in Rust. It scans one or more folders recursively and groups files whose **normalized names** match. It reports *candidate* duplicates: groups of files that may be copies of each other. It does not read file contents, and it never modifies, moves or deletes files.

## What counts as a candidate

File names are normalized before grouping:

- the name is compared in lowercase;
- a trailing numeric copy marker such as ` (1)` or ` (2)` is removed from the stem;
- the suffixes ` - copia` and ` copy` are removed from the stem;
- the extension is kept, so `photo.jpg` and `photo.png` are different keys.

For example, `report.pdf`, `Report (1).pdf` and `report - copy.pdf` fall into the same group. Other parenthesized text is kept, so `topic (final).txt` is not changed.

Because grouping uses names only, a group can contain files with different contents. Check each group before deleting anything. In a measurement on one folder, 38 of 100 sampled groups contained files with identical SHA-256 hashes (see the article for the method).

## Requirements

- A stable Rust toolchain with Cargo. [Author to add the exact version used for the measurements.]
- No external crates are needed. `Cargo.lock` is included for reproducibility.

Tested on 64-bit Windows 11. The code uses only the standard library and should build on other platforms, but this has not been tested.

## Build

```sh
cargo build --release
```

The executable is `target/release/duplicados-rust` (or `duplicados-rust.exe` on Windows).

## Usage

```sh
duplicados-rust [--preview] [--json <report.json>] [--html <report.html> [--abrir]] <folder> [folder ...]
```

| Option | Meaning |
|---|---|
| `--preview` | List every path of each group. Without it, at most three paths per group are shown. |
| `--json <file>` | Write a JSON report with the counts, timings, and groups. |
| `--html <file>` | Write an HTML report with a timing summary and a search box that filters the groups. |
| `--abrir` | Open the HTML report in the default browser (requires `--html`). |
| `-V`, `--version` | Print the version. |
| `-h`, `--help` | Print usage. |

Example:

```sh
duplicados-rust --preview --json report.json ~/Documents ~/Downloads
```

Warnings (for example, a path that cannot be read) are printed to standard error, and the run continues. Symbolic links are neither counted nor followed. The `.DS_Store` file is skipped.

## Tests

```sh
cargo test
```

The test suite contains six unit tests for the normalization rules and the report writers.

## Reproducing the measurements

Timings were collected with [Hyperfine](https://github.com/sharkdp/hyperfine) using two warm-up runs and ten measured runs per executable:

```sh
hyperfine --warmup 2 --runs 10 --export-json result.json "duplicados-rust <folder>"
```

Compare versions within the same session, because session effects of about 28 % were observed. Results depend on the folder contents, the file system and the cache state.

## Limitations

- Name-based groups are candidates, not proof of identical content.
- Recall (duplicates missed because their names differ) has not been measured.
- Content comparison with a cryptographic hash is not implemented yet.

## Versions

- **0.2.5**: standard library only; `--html`, `--abrir`, `--preview` and `-V`.
- **0.1.0**: uses external crates (walkdir, serde, serde_json). Grouping rules are the same.

## License

[To be completed by the author: name of the license, which must match the `LICENSE.txt` file in this repository.]

## Author

Jared Adolfo Saravia Saravia, School of Systems Engineering, Universidad Nacional de Cañete, Peru. Contact: 2301010310@undc.edu.pe

## Citation

[To be completed after the article is accepted.]
