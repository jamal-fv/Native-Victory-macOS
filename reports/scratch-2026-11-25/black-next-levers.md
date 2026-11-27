# Next black/lag levers (after getBytes sync fix)

Prove still paused. Side-build: `target-diag-next`.

## Ranked

1. **Sparse vertex input slot** — soft collapsed bound VBs onto Metal slots `0..n-1` (prep filtered zeros then `enumerate`). Origin keeps `(slot, buf, title)`. Content/menu draws often bind only slot 2 → soft misbound → zero vertex colour into intro RT. **Restored offline** (test green).
2. **Default texture SRV decode** — soft `View::Shader(r, None)` only `buffer_of`; origin maps texture resources to whole-Image. Prefer next if VB slot prove still black. Offline origin tests exist (`default_srv_uses_the_whole_registered_resource`).
3. **TEXTURE_2D_ARRAY / slices** — soft lacks array-slice decode; host hardcodes `slices: (0, MAX)`.
4. **Static sampler fill / movie planes / create_texture_over_memory** — already present; unused for intro (movie later; zero-copy SRV API unwired on both trees).

## Done offline this session

- Shared getBytes race → `wait_gpu` in `read_texture`
- `root_view` → `mapping_at` (no full mapping snapshot per draw)
- pending_mirror / page tables / textures watch (sha `891d3c` stack)
- **Vertex slot preserve** → `Draw.vertex_buffers: (slot, buf, title)`; prep + Metal bind; `a_draw_with_only_vertex_slot_two_submits_its_buffer` expects slot 2
