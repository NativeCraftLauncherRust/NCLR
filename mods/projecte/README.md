# ProjectE for Horizon (6-patch SDK)

This is the equivalence-exchange core ported to the pinned 6-patch Horizon SDK
(`69ab572` + patches 0001-0006). It builds with `cargo-horizon-mod build --wasm`
and verifies with `verify_mod.py` against `sdk-lock.json`.

Implemented on the 6-patch API only:

- EMC table loaded from upstream `pe_custom_conversions/*.json`, including tag
  rules resolved at lookup time, tooltip line, and a built-in fallback table.
  The same values ship as `assets/projecte/emc/*.json` so remote clients show
  the full table in tooltips without a new sync payload.
- Player knowledge attachment: balance and learned ids, saved across death and
  synced to the owning client.
- Transmutation table: 27-slot block/menu, slot rules, and server-side learning,
  burning, forgetting and EMC-priced output. The state machine is driven by
  `contents_changed` on the backing block entity, so it never depends on the
  newer `menu_clicked` menu-type patch.
- World transmutation with the philosopher's stone / tablet from upstream
  `pe_world_transmutations/*.json`, attached through a block tag.
- Core ProjectE items with vanilla templates, so the ids used by the data files
  and the world-transmutation hand items exist.

Deliberate 6-patch degradations:

- The custom transmutation screen (search, paging buttons, EMC bar) is not
  drawn; the vanilla 27-slot container display is used. Page state is kept in
  data slot 0 so a later screen can take over without changing the contract.
- World transmutation matches a block id and applies the result's default
  state; property-exact `origin`/`result` objects and sneak alternatives are
  ignored.
- Custom crafting recipe types (Klein stars, covalance repair) and the
  machines/entities/armour of upstream ProjectE are not part of this slice.

No engine patch beyond 0001-0006 is required at runtime.
