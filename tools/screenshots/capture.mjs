import { chromium } from 'playwright';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..', '..');
const viewsDir = path.join(repoRoot, 'src', 'views');
const outputDir = path.join(repoRoot, 'docs', 'assets', 'screenshots');
const fixtures = JSON.parse(fs.readFileSync(path.join(scriptDir, 'fixtures.json'), 'utf8'));
const cargoToml = fs.readFileSync(path.join(repoRoot, 'Cargo.toml'), 'utf8');
const version = cargoToml.match(/^version = "([^"]+)"/m)?.[1];
if (!version) throw new Error('Could not read the package version from Cargo.toml');

const catalogSource = fs.readFileSync(path.join(repoRoot, 'src', 'tools', 'catalog.rs'), 'utf8');
for (const tool of fixtures.tools) {
  if (!catalogSource.includes(`"${tool.name}"`)) {
    throw new Error(`Fixture tool is missing from src/tools/catalog.rs: ${tool.name}`);
  }
}

const staticFiles = {
  '/': ['index.html', 'text/html; charset=utf-8'],
  '/app.js': ['app.js', 'text/javascript; charset=utf-8'],
  '/pagination.js': ['pagination.js', 'text/javascript; charset=utf-8'],
  '/styles.css': ['styles.css', 'text/css; charset=utf-8']
};

const SESSION_COOKIE = 'odoo_mcp_session';

const state = {
  config: structuredClone(fixtures.config),
  tools: structuredClone(fixtures.tools),
  approvals: structuredClone(fixtures.approvals),
  sessions: new Set()
};

const connectionResults = {
  'erp.acme.example': { server_version: '17.0', latency_ms: 42 },
  'staging-erp.acme.example': { server_version: '16.0+e', latency_ms: 57 },
  'sandbox.acme.example': { server_version: '19.0', latency_ms: 38 },
  'finance.acme.example': { server_version: '17.0', latency_ms: 64 }
};

function parseCookies(header = '') {
  return Object.fromEntries(
    header
      .split(';')
      .map(part => part.trim())
      .filter(Boolean)
      .map(part => {
        const index = part.indexOf('=');
        return index >= 0 ? [part.slice(0, index), part.slice(index + 1)] : [part, ''];
      })
  );
}

function sendJson(response, status, body, headers = {}) {
  response.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    ...headers
  });
  response.end(JSON.stringify(body));
}

function readJson(request) {
  return new Promise((resolve, reject) => {
    let data = '';
    request.on('data', chunk => {
      data += chunk;
    });
    request.on('end', () => {
      if (!data.trim()) {
        resolve({});
        return;
      }
      try {
        resolve(JSON.parse(data));
      } catch (error) {
        reject(error);
      }
    });
    request.on('error', reject);
  });
}

function testConnection(payload) {
  let host = '';
  try {
    host = new URL(String(payload.url || '').trim()).host;
  } catch {
    host = '';
  }
  const result = connectionResults[host];
  if (!result) {
    return {
      status: 502,
      body: {
        ok: false,
        error: {
          code: 'CONNECTION_FAILED',
          message: 'Could not reach the Odoo server.',
          retryable: true
        }
      }
    };
  }
  return {
    status: 200,
    body: {
      ok: true,
      message: `Connected to Odoo ${result.server_version}`,
      server_version: result.server_version,
      rpc_transport: payload.rpc_transport || 'auto',
      latency_ms: result.latency_ms
    }
  };
}

const server = http.createServer(async (request, response) => {
  try {
    const url = new URL(request.url, 'http://127.0.0.1');
    const pathname = url.pathname;

    if (request.method === 'GET' && staticFiles[pathname]) {
      const [file, contentType] = staticFiles[pathname];
      response.writeHead(200, { 'Content-Type': contentType, 'Cache-Control': 'no-store' });
      response.end(fs.readFileSync(path.join(viewsDir, file)));
      return;
    }
    if (pathname === '/api/version' && request.method === 'GET') {
      sendJson(response, 200, { version });
      return;
    }
    if (pathname === '/api/login' && request.method === 'POST') {
      const body = await readJson(request);
      const valid =
        body.username === fixtures.credentials.username &&
        body.password === fixtures.credentials.password;
      if (!valid) {
        sendJson(response, 401, { error: 'Invalid credentials' });
        return;
      }
      const token = `demo-session-${state.sessions.size + 1}`;
      state.sessions.add(token);
      sendJson(
        response,
        200,
        { ok: true },
        { 'Set-Cookie': `${SESSION_COOKIE}=${token}; HttpOnly; SameSite=Strict; Path=/` }
      );
      return;
    }
    if (pathname === '/api/logout' && request.method === 'POST') {
      const token = parseCookies(request.headers.cookie)[SESSION_COOKIE];
      if (token) state.sessions.delete(token);
      sendJson(
        response,
        200,
        { ok: true },
        { 'Set-Cookie': `${SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0` }
      );
      return;
    }

    const token = parseCookies(request.headers.cookie)[SESSION_COOKIE];
    if (!state.sessions.has(token)) {
      sendJson(response, 401, { error: 'Unauthorized' });
      return;
    }

    if (pathname === '/api/config' && request.method === 'GET') {
      sendJson(response, 200, state.config);
      return;
    }
    if (pathname === '/api/tools' && request.method === 'GET') {
      sendJson(response, 200, { tools: state.tools });
      return;
    }
    if (pathname === '/api/tools' && request.method === 'POST') {
      const body = await readJson(request);
      const disabled = new Set(Array.isArray(body.disabled) ? body.disabled : []);
      state.config.global_settings.disabled_tools = [...disabled];
      for (const tool of state.tools) tool.enabled = !disabled.has(tool.name);
      response.writeHead(200);
      response.end();
      return;
    }
    if (pathname === '/api/approvals' && request.method === 'GET') {
      sendJson(response, 200, { approvals: state.approvals });
      return;
    }
    if (pathname === '/api/profile' && request.method === 'GET') {
      sendJson(response, 200, {
        username: fixtures.credentials.username,
        credential_source: 'environment',
        active_sessions: state.sessions.size,
        ui_bind: '127.0.0.1:3333',
        version
      });
      return;
    }
    if (pathname === '/api/instances/test' && request.method === 'POST') {
      const body = await readJson(request);
      const result = testConnection(body);
      sendJson(response, result.status, result.body);
      return;
    }
    if (pathname === '/api/audit' && request.method === 'GET') {
      sendJson(response, 200, { events: [] });
      return;
    }

    const approvalRoute = pathname.match(/^\/api\/approvals\/([^/]+)\/(approve|reject)$/);
    if (approvalRoute && request.method === 'POST') {
      const approval = state.approvals.find(item => item.id === approvalRoute[1]);
      if (!approval) {
        sendJson(response, 400, { error: 'Unknown approval request' });
        return;
      }
      approval.state = approvalRoute[2] === 'approve' ? 'approved' : 'rejected';
      sendJson(response, 200, { approval });
      return;
    }

    sendJson(response, 404, { error: 'Not found' });
  } catch (error) {
    sendJson(response, 500, { error: String(error) });
  }
});

function attachDiagnostics(page, problems) {
  page.on('pageerror', error => problems.push(`pageerror: ${error.message}`));
  page.on('console', message => {
    if (message.type() !== 'error') return;
    const text = message.text();
    if (text.includes('status of 401')) return;
    problems.push(`console: ${text}`);
  });
  page.on('requestfailed', request => {
    problems.push(`requestfailed: ${request.url()} (${request.failure()?.errorText || 'unknown'})`);
  });
}

async function launchBrowser() {
  try {
    return await chromium.launch();
  } catch (error) {
    console.warn(
      `Bundled Chromium is unavailable (${String(error.message).split('\n')[0]}); using installed Google Chrome.`
    );
    return await chromium.launch({ channel: 'chrome' });
  }
}

async function settle(page) {
  await page.evaluate(() => (document.fonts ? document.fonts.ready : true));
  await page.waitForTimeout(150);
}

async function waitForCount(page, selector, count) {
  await page.waitForFunction(
    ([target, expected]) => document.querySelectorAll(target).length === expected,
    [selector, count]
  );
}

function tracker() {
  const names = [];
  return {
    names,
    async shot(page, name) {
      await page.screenshot({ path: path.join(outputDir, name), animations: 'disabled' });
      names.push(name);
      console.log(`captured ${name}`);
    }
  };
}

fs.mkdirSync(outputDir, { recursive: true });
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const { port } = server.address();
const baseUrl = `http://127.0.0.1:${port}`;
const problems = [];
const { names, shot } = tracker();
const browser = await launchBrowser();

try {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 960 },
    deviceScaleFactor: 2,
    colorScheme: 'dark'
  });
  const page = await context.newPage();
  attachDiagnostics(page, problems);
  await page.addInitScript(() => localStorage.setItem('theme', 'dark'));

  await page.goto(baseUrl, { waitUntil: 'domcontentloaded' });
  await page.locator('.login-card').waitFor({ state: 'visible' });
  await page.waitForFunction(
    expected => document.querySelector('.login-foot')?.textContent.includes(`v${expected}`),
    version
  );
  await page.addStyleTag({
    content: '*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}'
  });
  await settle(page);
  await shot(page, 'login.png');

  await page.locator('input[name="username"]').fill(fixtures.credentials.username);
  await page.locator('input[name="password"]').fill(fixtures.credentials.password);
  await page.locator('button[type="submit"]').click();
  await page.locator('.admin-shell').waitFor({ state: 'visible' });
  await page.waitForFunction(
    expected => document.querySelector('.topbar-right .pill')?.textContent.includes(expected),
    `v${version}`
  );
  await waitForCount(page, '.instances-panel .instance-card', fixtures.config.instances.length);
  await page.waitForFunction(() =>
    document.querySelector('.system-meta')?.textContent.includes('127.0.0.1:3333')
  );
  await page.locator('.approvals-panel .approval-item-card').waitFor({ state: 'visible' });
  await waitForCount(page, '.tool-preview-item', 3);

  const firstCard = page.locator('.instances-panel .instance-card').first();
  await firstCard.getByRole('button', { name: 'Test connection for Production ERP' }).click();
  await firstCard
    .locator('.test-banner')
    .filter({ hasText: 'Connected to Odoo 17.0' })
    .waitFor({ state: 'visible' });
  await settle(page);
  await page.evaluate(() => window.scrollTo(0, 0));
  await shot(page, 'overview-dark.png');

  await page.locator('.topbar-right .icon-btn').click();
  await page.waitForFunction(() => document.documentElement.classList.contains('light'));
  await settle(page);
  await shot(page, 'overview-light.png');
  await page.locator('.topbar-right .icon-btn').click();
  await page.waitForFunction(() => !document.documentElement.classList.contains('light'));
  await settle(page);

  await page.locator('.nav-item[title="Instances"]').click();
  await page.locator('.page-head h1').filter({ hasText: 'Odoo instances' }).waitFor();
  await waitForCount(page, '.instance-card', fixtures.config.instances.length);
  await page
    .locator('.instance-card')
    .first()
    .locator('.test-banner')
    .filter({ hasText: 'Connected to Odoo 17.0' })
    .waitFor({ state: 'visible' });
  await settle(page);
  await shot(page, 'instances.png');

  await page.getByRole('button', { name: 'Edit Production ERP' }).click();
  await page.locator('.modal-card').waitFor({ state: 'visible' });
  await page.locator('.modal-footer .btn.good').click();
  await page
    .locator('.modal-card .test-banner')
    .filter({ hasText: 'Connected to Odoo 17.0' })
    .waitFor({ state: 'visible' });
  await settle(page);
  await shot(page, 'instance-connection.png');

  await page.locator('.fold-row').filter({ hasText: 'Scoped policy' }).click();
  await page.locator('.policy-editor').waitFor({ state: 'visible' });
  await page.locator('.policy-editor').scrollIntoViewIfNeeded();
  await settle(page);
  await shot(page, 'instance-policy.png');
  await page.locator('.modal-close').click();
  await page.locator('.modal-card').waitFor({ state: 'detached' });

  await page.locator('.nav-item[title="Folders"]').click();
  await page.locator('.page-head h1').filter({ hasText: 'Folders' }).waitFor();
  await waitForCount(page, '.prompt-card', fixtures.config.folders.length);
  await settle(page);
  await shot(page, 'folders.png');

  await page.locator('.nav-item[title="Tool surface"]').click();
  await page.locator('.page-head h1').filter({ hasText: 'Tool surface' }).waitFor();
  await waitForCount(page, '.tool-row', 20);
  await settle(page);
  await shot(page, 'tools.png');

  await page.locator('.nav-item[title="AI prompts"]').click();
  await page.locator('.page-head h1').filter({ hasText: 'AI prompts' }).waitFor();
  await waitForCount(page, '.prompt-card', fixtures.config.prompts.length);
  await settle(page);
  await shot(page, 'prompts.png');

  await page.locator('.nav-item[title="Approvals"]').click();
  await page.locator('.page-head h1').filter({ hasText: 'Approval inbox' }).waitFor();
  await waitForCount(page, '.approval-card', fixtures.approvals.length);
  await settle(page);
  await shot(page, 'approvals.png');

  await page.locator('.nav-item[title="Profile"]').click();
  await page.locator('.page-head h1').filter({ hasText: 'Administrator profile' }).waitFor();
  await page.locator('.profile-hero').waitFor({ state: 'visible' });
  await page.locator('.security-list').waitFor({ state: 'visible' });
  await settle(page);
  await shot(page, 'profile.png');

  const storage = await context.storageState();
  const mobileContext = await browser.newContext({
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 2,
    isMobile: true,
    colorScheme: 'dark',
    storageState: storage
  });
  const mobilePage = await mobileContext.newPage();
  attachDiagnostics(mobilePage, problems);
  await mobilePage.addInitScript(() => localStorage.setItem('theme', 'dark'));
  await mobilePage.goto(baseUrl, { waitUntil: 'domcontentloaded' });
  await mobilePage.locator('.admin-shell').waitFor({ state: 'visible' });
  await mobilePage.locator('.mobile-bar').waitFor({ state: 'visible' });
  await mobilePage.locator('.instance-card').first().waitFor({ state: 'visible' });
  await settle(mobilePage);
  await shot(mobilePage, 'mobile-overview.png');
  await mobilePage.getByRole('button', { name: 'Open navigation' }).click();
  await mobilePage.locator('.admin-shell.nav-open').waitFor();
  await settle(mobilePage);
  await shot(mobilePage, 'mobile-navigation.png');
  await mobileContext.close();
  await context.close();
} finally {
  await browser.close();
  await new Promise(resolve => server.close(resolve));
}

if (problems.length) {
  console.error('Browser diagnostics reported problems:');
  for (const problem of problems) console.error(`- ${problem}`);
  process.exitCode = 1;
} else {
  console.log(`Captured ${names.length} screenshots to ${path.relative(repoRoot, outputDir)}`);
}
