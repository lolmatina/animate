import fsd from "@feature-sliced/steiger-plugin";
import { defineConfig } from "steiger";

export default defineConfig([
  ...fsd.configs.recommended,
  {
    rules: {
      // The app has one page, so every widget and feature has one user and
      // this rule would merge the slices of design doc §8.1 back into it.
      // Every other FSD rule applies.
      "fsd/insignificant-slice": "off",
    },
  },
]);
