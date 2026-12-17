// SPDX-License-Identifier: GPL-3.0-only

import { readFileSync } from "node:fs";

import { defineConfig, type Plugin } from "vite";

/**
 * Node (which runs the tests) insists on `with { type: "json" }`, while the
 * development server answers such imports with a script. The finished build
 * is not affected.
 */
const jsonImports: Plugin = {
  name: "json-imports",
  apply: "serve",
  enforce: "pre",
  transform: (code, id) =>
    id.endsWith(".ts") ? code.replaceAll(/,?\s*(\{ )?with:? \{ type: "json" \}( \})?/g, "") : null,
};

const recordedCore: Plugin = {
  name: "recorded-core",
  enforce: "pre",
  resolveId: (source) =>
    source.endsWith("/bridge.ts") && !source.includes("dev/")
      ? new URL("./dev/bridge.ts", import.meta.url).pathname
      : null,
};

/** The pictures of The Vault straight from where the core gets them. */
const recordedVault: Plugin = {
  name: "recorded-vault",
  configureServer(server) {
    server.middlewares.use("/vault/", (request, response) => {
      const path = new URL(request.url ?? "", "http://x").pathname.slice(1);
      const [name = "", page] = path.split("/");
      if (name === "mods") {
        const store = page === "i" ? "https://unreal-archive-img.s3.sgp.io.cloud.ovh.net/" : "https://unrealarchive.org/";
        response.writeHead(302, { Location: store + path.slice("mods/i/".length) }).end();
        return;
      }
      const { pictures, books } = JSON.parse(readFileSync("../crates/core/src/vault.json", "utf8"));
      const at = "https://archive.org/download/";
      const picture = pictures[name];
      const book = books[name];
      const address = picture
        ? `${at}${picture.item}/${page === "small" ? picture.file.replace(/\.\w+$/, "_thumb.jpg") : picture.file}`
        : book && `${at}${book.item}/page/n${page}_w${book.width}.jpg`;
      response.statusCode = address ? 302 : 404;
      if (address) response.setHeader("Location", address);
      response.end();
    });
  },
};

export default defineConfig(({ command, mode }) => {
  // `npm run preview-browser` shows the interface in a normal browser, with
  // recorded answers of the core instead of the app (see dev/bridge.ts).
  const inBrowser = command === "serve" && mode === "browser";
  return {
    // Relative addresses, so that the same build works under every scheme the
    // different web views use for the app's own pages.
    base: "./",
    clearScreen: false,
    server: { port: 5173, strictPort: true, host: "localhost" },
    plugins: [jsonImports, ...(inBrowser ? [recordedCore, recordedVault] : [])],
    publicDir: inBrowser ? "../assets/app-art" : false,
    build: {
      // WebKit of macOS 13, and what WebView2 and current WebKitGTK understand.
      target: ["safari16", "chrome120"],
      // Nothing inlined as data: addresses; the content rules forbid them.
      assetsInlineLimit: 0,
      modulePreload: { polyfill: false },
      sourcemap: false,
    },
  };
});
