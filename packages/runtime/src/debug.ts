// @ani-mate/runtime/debug: diagnostics, not part of the main API.
//
//   import { onTick } from "@ani-mate/runtime/debug";
//   const off = onTick(({ ms, instances, active, playing }) => { ... });
export { onTick } from "./scheduler";
export type { TickStats } from "./scheduler";
