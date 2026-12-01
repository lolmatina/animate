// @ani-mate/element: importing this module registers <ani-mate>.
//
//   import "@ani-mate/element";
//   <ani-mate src="/button.anim" fit="cover"></ani-mate>
import { AniMateElement } from "./element";

export { AniMateElement };
export type { AniMateElementEventMap } from "./element";

if (typeof customElements !== "undefined" && !customElements.get("ani-mate")) {
  customElements.define("ani-mate", AniMateElement);
}

declare global {
  interface HTMLElementTagNameMap {
    "ani-mate": AniMateElement;
  }
}
