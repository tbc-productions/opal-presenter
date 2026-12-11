# Performance budgets

`opal-cli budgets` times these operations against their limits:

| What | Limit |
|---|---|
| Saving a song (median) | 20 ms |
| Opening 2,000 songs with the search index (an ordinary start) | 500 ms |
| Searching 2,000 songs as someone types (99 in 100 keystrokes) | 50 ms |
| Opening 2,000 songs without a search index (a new computer) | 20 s |
| Drawing a new slide at 4K, including reading it back from the GPU (median) | 150 ms |

```bash
cargo build --release -p opal-cli
target/release/opal-cli budgets            # 2,000 songs
target/release/opal-cli budgets --songs 10000
```

Every library step goes through the core, as the interface's commands do.
The 4K drawing reads the picture back from the GPU, which outputs never do,
so it is an upper bound; without a GPU it is skipped. Slide changes have
their own limit in the [soak test](soak.md).

The command prints a table and exits with an error when a budget is
exceeded. The test suite runs it on 40 songs to check it still works; the
limits themselves are for release builds.
