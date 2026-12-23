const { test, expect } = require('@playwright/test');
const fs = require('node:fs');
const path = require('node:path');

// Vercel serves the CSP (vercel.json), not the static server, so attach the
// same policy to every document this test loads.
const vercel = JSON.parse(fs.readFileSync(path.join(__dirname, '../../vercel.json'), 'utf8'));
const csp = vercel.headers
  .flatMap((rule) => rule.headers)
  .find((header) => header.key === 'Content-Security-Policy').value;

test.beforeEach(async ({ page }) => {
  await page.route('**/*', async (route) => {
    if (route.request().resourceType() !== 'document') return route.continue();
    const response = await route.fetch();
    await route.fulfill({
      response,
      headers: { ...response.headers(), 'content-security-policy': csp },
    });
  });
  await page.addInitScript(() => {
    document.addEventListener('securitypolicyviolation', (event) => {
      console.error(`CSP violation: ${event.violatedDirective} ${event.blockedURI}`);
    });
  });
});

// Collects console errors, uncaught exceptions and CSP violations for a page.
function collectErrors(page) {
  const errors = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') errors.push(msg.text());
  });
  page.on('pageerror', (error) => errors.push(error.message));
  return errors;
}

test('page loads without console errors or CSP violations', async ({ page }) => {
  const errors = collectErrors(page);
  await page.goto('/');
  await expect(page.locator('#theme-toggle')).toBeVisible();
  await page.waitForLoadState('load');
  expect(errors).toEqual([]);
});

test('language switch updates the document language', async ({ page }) => {
  const errors = collectErrors(page);
  await page.goto('/');
  await page.locator('#language-selector').selectOption('es');
  await expect(page.locator('html')).toHaveAttribute('lang', 'es');
  expect(errors).toEqual([]);
});

test('theme toggle switches the theme', async ({ page }) => {
  const errors = collectErrors(page);
  await page.goto('/');
  const root = page.locator('html');
  const toggle = page.locator('#theme-toggle');
  const before = await root.getAttribute('data-theme');
  await toggle.click();
  await expect(root).not.toHaveAttribute('data-theme', before);
  expect(errors).toEqual([]);
});

test('AI diagnostic simulator completes', async ({ page }) => {
  const errors = collectErrors(page);
  await page.goto('/');
  await page.locator('#tab-ai').click();
  await page.locator('#btn-test-ai').click();
  await expect(page.getByText(/Diagnostic Complete/)).toBeVisible({ timeout: 10000 });
  expect(errors).toEqual([]);
});
