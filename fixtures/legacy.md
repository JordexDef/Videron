# Legacy workspace fixtures

These four synthetic files contain the same active workspace, **Маяк**. All note contents, artwork, IDs and timestamps are test data.

| File | Expected source |
| --- | --- |
| [legacy.space](legacy.space) | `space` in a version 1 `videron.space` document. Ignore `space._videronSync` when comparing content. |
| [legacy-v1.json](legacy-v1.json) | `spaces.personal` |
| [legacy-v2.json](legacy-v2.json) | `spaces.personal`. A separate inactive `demo` space contains a single sealed test note so the original serializer selects v2. |
| [legacy-v3.json](legacy-v3.json) | `spaces.beacon`. The first entry, `personal`, is intentionally empty. |

## Expected map

* Root holds six notes. The `frame` rectangle, `caption` text, `brief` and `palette` share a group. The quick note `compass` is pinned. The three columns of `launch` hold `draft`, `review` and `done` in zero-based slots 0, 4 and 2.
* Folder `studio` holds the canvas `poster`, the pen stroke `wave` and the two notes `blue` and `amber` in slots 0 and 3 of the ordinary grid `swatches`. The first seat is at (68, −52), the last at (204, 66).
* Folder `references` inside `studio` holds the CSV note `coast`.
* Seven explicit links include three across pages, `brief → poster`, `compass → coast` and `poster → coast`. Three additional pairs share tags.

## How these were checked

The original Videron JavaScript helpers created and validated the notes and serialized the catalogs. An isolated copy of the Go storage packages used a temporary profile, `vault.NewNoteValidator`, `Store.Create` and `Catalog.SaveSnapshot`. The original readers `readLibrary`, `Catalog.Load` and `Store.Open` verified the resulting files. To repeat the folder check, copy `legacy.space` as `Videron.space` into an empty test directory and use a disposable profile for the original reader. Compare the returned JSON with the active catalog payload. The workspace lineage and the sealed demo envelope vary across regenerations.
