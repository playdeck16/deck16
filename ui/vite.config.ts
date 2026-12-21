// SPDX-License-Identifier: GPL-3.0-only

import { existsSync, readFileSync } from "node:fs";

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
        response.writeHead(302, { Location: store + path.slice("mods/i/".length).replace(/\/(small|show)$/, "") }).end();
        return;
      }
      // Those that come with the app.
      const shipped = path.replace(/\.webp$/, "").replaceAll("/", "_");
      const own = `../assets/app-art/vault/${shipped}.webp`;
      if (/^[\w-]+$/.test(shipped) && existsSync(own)) {
        response.setHeader("Content-Type", "image/webp");
        response.end(readFileSync(own));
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

/**
 * The tracker music player, libopenmpt as WebAssembly with chiptune3's audio
 * worklet, as one file: a worklet cannot load the second file it imports
 * once the build has renamed it. `virtual:openmpt-worklet` is its address.
 */
const openmptWorklet: Plugin = {
  name: "openmpt-worklet",
  resolveId: (id) => (id === "virtual:openmpt-worklet" ? "\0openmpt-worklet" : null),
  load(id) {
    if (id !== "\0openmpt-worklet") return null;
    if (this.meta.watchMode) return `export default "/openmpt.worklet.js";`;
    const ref = this.emitFile({ type: "asset", name: "openmpt.worklet.js", source: workletSource() });
    return `export default import.meta.ROLLUP_FILE_URL_${ref};`;
  },
  configureServer(server) {
    server.middlewares.use("/openmpt.worklet.js", (_, response) => {
      response.setHeader("Content-Type", "text/javascript");
      response.end(workletSource());
    });
  },
};

function workletSource(): string {
  const at = new URL("./node_modules/chiptune3/", import.meta.url);
  const library = readFileSync(new URL("libopenmpt.worklet.js", at), "utf8");
  const worklet = readFileSync(new URL("chiptune3.worklet.js", at), "utf8");
  const exported = "export default libopenmpt;";
  const imported = "import libopenmptPromise from './libopenmpt.worklet.js'";
  if (!library.trimEnd().endsWith(exported) || !worklet.includes(imported)) {
    throw new Error("chiptune3 has changed: look at the openmpt worklet again");
  }
  // The library in a scope of its own: both name something `libopenmpt`.
  // Messages wait until it is ready; before, the worklet would drop them.
  return [
    "const openmptLoading = (() => {",
    library.trimEnd().slice(0, -exported.length),
    "return libopenmpt; })()();",
    worklet.replace(imported, "const libopenmptPromise = () => openmptLoading"),
    "{ const handle = MPT.prototype.handleMessage_;",
    "MPT.prototype.handleMessage_ = function (message) { openmptLoading.then(() => handle.call(this, message)); }; }",
  ].join("\n");
}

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
    plugins: [jsonImports, openmptWorklet, ...(inBrowser ? [recordedCore, recordedVault] : [])],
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
