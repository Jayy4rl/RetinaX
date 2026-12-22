// Every component in components/ must be loaded by the page (#579): scripts by
// index.html, stylesheets by index.html or an @import in styles.css.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const dir = path.join(__dirname, 'components');
const html = fs.readFileSync(path.join(__dirname, 'index.html'), 'utf8');
const css = fs.readFileSync(path.join(__dirname, 'styles.css'), 'utf8');

const files = fs.readdirSync(dir).filter((f) => /\.(js|css)$/.test(f) && !f.endsWith('.test.js'));

for (const file of files) {
  test(`components/${file} is loaded by the page`, () => {
    const ref = `components/${file}`;
    const loaded = file.endsWith('.js')
      ? html.includes(`src="${ref}"`)
      : html.includes(`href="${ref}"`) || css.includes(`'./${ref}'`);
    assert.ok(loaded, `${ref} is never loaded; load it or remove it`);
  });
}
