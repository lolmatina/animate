// @ani-mate/runtime: plays AniMate files on a canvas.
//
//   const anim = await AniMate.load({ src: "/button.anim", canvas });
//
// One wasm module and one engine per page, loaded on the first `load`; one
// shared requestAnimationFrame loop for every instance.
export { AniMate } from "./animate";
export type { AniMateEvent, Alignment, Fit, LoadOptions, Renderer } from "./animate";
