// Makes every version of the logo from logo.svg. Run it with `make assets`.
import { chromium } from "../pkg/web/node_modules/@playwright/test";

const TEAL = "#007595"; // --primary in pkg/web/src/styles.css
const LIGHT = "#ecfeff"; // --primary-foreground

const assets = import.meta.dir;
const generated = `${assets}/generated`; // pkg/web/public has links to what the web app serves

const logo = await Bun.file(`${assets}/logo.svg`).text();
const inside = logo.replace(/<svg[^>]*>|<\/svg>/g, "").trim();
const colored = (color: string) => logo.replaceAll("#000", color);

/** The logo in the middle of a square. Phones cut off the corners, and Android all but the middle 80%. */
const icon = (color: string, background: string) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">
  <rect width="512" height="512" fill="${background}"/>
  <g transform="translate(56 56) scale(.78125)">
  ${inside.replaceAll("#000", color)}
  </g>
</svg>
`;

const svgs = {
  "logo-on-light": colored(TEAL),
  "logo-on-dark": colored(LIGHT),
  "app-icon": icon(TEAL, "#fff"),
  "app-icon-dark": icon(LIGHT, TEAL),
};
for (const [name, svg] of Object.entries(svgs))
  await Bun.write(`${generated}/${name}.svg`, svg);

// A tab may be light or dark
const style = `<style>
    :root { color: ${TEAL} }
    @media (prefers-color-scheme: dark) { :root { color: ${LIGHT} } }
  </style>`;
await Bun.write(`${generated}/favicon.svg`, colored("currentColor").replace(/<svg[^>]*>/, `$&\n  ${style}`));

const browser = await chromium.launch();
for (const size of [180, 192, 512]) {
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  await page.setContent(`<style>body { margin: 0 } svg { display: block }</style>${svgs["app-icon"]}`);
  await page.screenshot({ path: `${generated}/app-icon-${size}.png` });
}
await browser.close();
