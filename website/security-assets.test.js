const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const html = fs.readFileSync(path.join(__dirname, 'index.html'), 'utf8');

function externalScriptTags(source) {
  return [...source.matchAll(/<script\b[^>]*\bsrc="([^"]+)"[^>]*>/g)].map((m) => m[0]);
}

test('external scripts are pinned and include SRI attributes', () => {
  const scripts = externalScriptTags(html).filter((tag) => tag.includes('https://'));
  assert.ok(scripts.length > 0, 'expected external scripts');
  for (const tag of scripts) {
    assert.match(tag, /\bintegrity="sha384-[A-Za-z0-9+/=]+"/, `missing integrity: ${tag}`);
    assert.match(tag, /\bcrossorigin="anonymous"/, `missing crossorigin: ${tag}`);
    assert.doesNotMatch(tag, /@next\//, `unpinned @next tag: ${tag}`);
  }
});

test('external stylesheets that support SRI include integrity attributes', () => {
  const links = [...html.matchAll(/<link\b[^>]*rel="stylesheet"[^>]*>/g)].map((m) => m[0]);
  const external = links.filter((tag) => tag.includes('https://'));
  for (const tag of external) {
    assert.match(tag, /\bintegrity="sha384-[A-Za-z0-9+/=]+"/, `missing integrity: ${tag}`);
    assert.match(tag, /\bcrossorigin="anonymous"/, `missing crossorigin: ${tag}`);
    assert.doesNotMatch(tag, /@next\//, `unpinned @next tag: ${tag}`);
  }
});
