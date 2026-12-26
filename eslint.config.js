import js from "@eslint/js";
import hooks from "eslint-plugin-react-hooks";
import ts from "typescript-eslint";

export default ts.config(
  js.configs.recommended,
  ...ts.configs.strict,
  {
    // noUncheckedIndexedAccess already forces every index to be handled. `!` marks those proven safe.
    rules: { "@typescript-eslint/no-non-null-assertion": "off" },
  },
  { files: ["src/**/*.{ts,tsx}"], ...hooks.configs.flat.recommended },
  { files: ["e2e/**", "scripts/**"], languageOptions: { globals: { process: "readonly", console: "readonly", setTimeout: "readonly", document: "readonly", window: "readonly", fetch: "readonly", URL: "readonly", Buffer: "readonly" } } },
);
