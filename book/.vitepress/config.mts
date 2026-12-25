import { readFileSync } from "node:fs";
import { defineConfig } from "vitepress";

// The colours for Flowt come from the extension for VS Code.
const grammar = JSON.parse(
  readFileSync(new URL("../../editors/vscode/syntaxes/flowt.tmLanguage.json", import.meta.url), "utf8"),
);

// Flowt's documentation, published at https://ahutlet.github.io/flowt/ by
// .github/workflows/book.yml. Pages from outside this folder come in with
// "@include", so each text has only one home.
export default defineConfig({
  title: "Flowt",
  titleTemplate: ":title · Flowt",
  description: "Flowt is a compiled systems language that reads like instructions: agents write it, and people can follow it.",
  lang: "en-CA",
  srcDir: "src",
  base: "/flowt/",
  cleanUrls: true,
  ignoreDeadLinks: "localhostLinks",
  lastUpdated: false,
  sitemap: { hostname: "https://ahutlet.github.io/flowt/" },
  head: [
    ["link", { rel: "icon", type: "image/png", href: "/flowt/images/mark.png" }],
    ["meta", { name: "theme-color", content: "#0073fc" }],
    ["meta", { property: "og:title", content: "Flowt" }],
    ["meta", { property: "og:description", content: "A compiled language that reads like instructions" }],
    ["meta", { property: "og:image", content: "https://ahutlet.github.io/flowt/images/chess.png" }],
  ],
  markdown: {
    languages: [{ ...grammar, name: "flowt" }],
    config(md) {
      // The spec and others link to files in the repository, beside them.
      md.core.ruler.before("linkify", "repository", (state) => {
        for (const block of state.tokens) {
          for (const token of block.children ?? []) {
            const href = token.type === "link_open" ? token.attrGet("href") : null;
            if (href && /^(\.\/)?(examples|benchmarks|docs|agents|library|tests|src)\/.*\.\w+$/.test(href)) {
              token.attrSet("href", "https://github.com/ahutlet/flowt/blob/main/" + href.replace(/^\.\//, ""));
            }
          }
        }
      });
      // Braces in Flowt are not a place for a value of Vue.
      const inline = md.renderer.rules.code_inline!;
      md.renderer.rules.code_inline = (...all) => inline(...all).replace("<code", "<code v-pre");
    },
  },
  themeConfig: {
    logo: "/images/mark.png",
    siteTitle: "Flowt",
    nav: [
      { text: "Start", link: "/start/install", activeMatch: "^/start/" },
      { text: "Learn", link: "/learn/values", activeMatch: "^/(learn|read)/" },
      { text: "Agents", link: "/agents/skills", activeMatch: "^/agents/" },
      { text: "Reference", link: "/reference/library", activeMatch: "^/reference/" },
      { text: "Releases", link: "https://github.com/ahutlet/flowt/releases" },
    ],
    socialLinks: [{ icon: "github", link: "https://github.com/ahutlet/flowt" }],
    sidebar: [
      {
        text: "Start",
        items: [
          { text: "What Flowt is", link: "/" },
          { text: "Installing Flowt", link: "/start/install" },
          { text: "Your first program", link: "/start/first-program" },
          { text: "Coming from another language", link: "/start/other-languages" },
          { text: "Reading Flowt", link: "/read/reading" },
          { text: "Editors", link: "/start/editor" },
        ],
      },
      {
        text: "With an agent",
        items: [
          { text: "Skills for your agent", link: "/agents/skills" },
          { text: "Working together", link: "/agents/together" },
          { text: "The guide for agents", link: "/agents/guide" },
          { text: "More of the library", link: "/agents/library" },
          { text: "How well agents do", link: "/agents/results" },
        ],
      },
      {
        text: "Learn Flowt",
        items: [
          { text: "Values and text", link: "/learn/values" },
          { text: "Decisions and loops", link: "/learn/decisions" },
          { text: "Functions", link: "/learn/functions" },
          { text: "Lists and maps", link: "/learn/lists" },
          { text: "Things and choices", link: "/learn/things" },
          { text: "Missing and failing", link: "/learn/missing" },
          { text: "Copying and changing", link: "/learn/owners" },
          { text: "Tests", link: "/learn/tests" },
          { text: "Input and files", link: "/learn/files" },
          { text: "Patterns", link: "/learn/patterns" },
          { text: "Dates", link: "/learn/dates" },
          { text: "JSON", link: "/learn/json" },
          { text: "Tables", link: "/learn/tables" },
          { text: "Math", link: "/learn/math" },
          { text: "Options", link: "/learn/options" },
          { text: "Databases", link: "/learn/database" },
          { text: "A web page", link: "/learn/web" },
          { text: "Pages from files", link: "/learn/pages" },
          { text: "Logins and uploads", link: "/learn/logins" },
          { text: "Emails", link: "/learn/email" },
          { text: "Putting a site online", link: "/learn/online" },
          { text: "Other programs", link: "/learn/programs" },
          { text: "Larger programs", link: "/learn/larger" },
          { text: "Libraries", link: "/learn/libraries" },
        ],
      },
      {
        text: "Reference",
        items: [
          { text: "Commands", link: "/reference/commands" },
          { text: "Library", link: "/reference/library" },
          { text: "All errors", link: "/reference/errors" },
          { text: "The whole language", link: "/reference/language" },
          { text: "Changes", link: "/reference/changes" },
        ],
      },
      {
        text: "Inside",
        items: [
          { text: "How the compiler works", link: "/inside/compiler" },
          { text: "Speed", link: "/inside/speed" },
          { text: "Building and testing", link: "/inside/building" },
        ],
      },
    ],
    outline: { level: [2, 3], label: "On this page" },
    search: { provider: "local" },
    editLink: {
      pattern: "https://github.com/ahutlet/flowt/edit/main/book/src/:path",
      text: "Edit this page on GitHub",
    },
    docFooter: { prev: "Previous", next: "Next" },
    footer: {
      message: 'Flowt is free software under the <a href="https://github.com/ahutlet/flowt/blob/main/LICENSE">MIT licence</a>.',
    },
  },
});
