(() => {
  'use strict';

  const zh = {
    'Workspace actions': '工作区操作',
    'Scan Workspace': '扫描工作区',
    'Run Health Check': '运行环境检查',
    'WebForms Projects': 'WebForms 项目',
    'IIS Express Sites': 'IIS Express 站点',
    'Running Processes (Attach)': '运行中的进程（附加调试）',
    Refresh: '刷新',
    'Environment Health': '环境检查',
    'WebForms action failed': 'WebForms 操作失败',
    OK: '确定',
    'BeforeBuild can transform Web.config': 'BeforeBuild 可能改写 Web.config',
    'Create/Update Run Config': '创建或更新运行配置',
    'Safe Build': '安全编译',
    'Full Build': '完整编译',
    Clean: '清理',
    Rebuild: '重新生成',
    'Build Solution': '生成解决方案',
    'Admin required': '需要管理员权限',
    'App Pool': '应用程序池',
    'Open .csproj': '打开 .csproj',
    'Stale physical path': '物理路径已过时',
    'No bindings reported.': '未报告站点绑定。',
    Attach: '附加',
    'Visual Studio MSBuild': 'Visual Studio MSBuild',
    '.NET Framework 4.x Reference Assemblies': '.NET Framework 4.x 引用程序集',
    'Not detected': '未检测到',
    'Not reported': '未报告',
    Detected: '已检测到',
    'netfxdbg version': 'netfxdbg 版本',
    'Roslyn BuildHost-net472': 'Roslyn BuildHost-net472',
    '.NET SDKs': '.NET SDK',
    'Install netfxdbg 0.4.0 or later using debugger/scripts/install-local.ps1, then restart OpenIDEA.': '请运行 debugger/scripts/install-local.ps1 安装 netfxdbg 0.4.0 或更新版本，然后重启 OpenIDEA。',
    'In Visual Studio Installer, select ASP.NET and web development.': '请在 Visual Studio Installer 中勾选「ASP.NET 和 Web 开发」。',
    'Install Roslyn in OpenIDEA Settings → Languages and frameworks → Language servers, and install the .NET 10 SDK.': '请在 OpenIDEA「设置 → 语言和框架 → 语言服务器」安装 Roslyn，并安装 .NET 10 SDK。',
    'Missing targeting pack': '缺少目标框架包',
    'Install the matching Targeting Pack or': '请安装对应的 Targeting Pack，或添加',
    'Required IIS Express executable is missing': '缺少项目所需的 IIS Express 程序',
    'Waiting for workspace data…': '正在等待工作区数据…',
    'No WebForms projects found. Scan the workspace after opening a solution directory.': '未发现 WebForms 项目。打开解决方案目录后扫描工作区。',
    'No sites found in applicationhost.config.': '未在 applicationhost.config 中发现站点。',
    'No attachable processes found. Start IIS Express and refresh this list.': '未发现可附加的进程。请启动 IIS Express，然后刷新列表。',
    'Run a health check to detect development tools.': '运行环境检查以检测开发工具。',
    'Open the WebForms panel in OpenIDEA to view workspace data.': '请在 OpenIDEA 中打开 WebForms 面板以查看工作区数据。',
    'Waiting for OpenIDEA…': '正在等待 OpenIDEA…',
    'Action completed.': '操作已完成。',
    'OpenIDEA did not confirm the result. Check the IDE output before trying again.': 'OpenIDEA 未确认结果。请查看 IDE 输出后再重试。',
    'Check the OpenIDEA output for details and try again.': '请查看 OpenIDEA 输出以了解详情，然后重试。',
  };

  const host = window.openidea;
  const byId = (id) => document.getElementById(id);
  const main = document.querySelector('main');
  const dialog = byId('error-dialog');
  const pending = new Map();
  const updateField = { 'scan-workspace': 'projects', 'refresh-ps': 'processes', 'health-check': 'env' };
  const snapshot = { projects: null, sites: null, processes: null, env: null };
  let locale = 'en';
  let status = host ? 'Waiting for workspace data…' : 'Open the WebForms panel in OpenIDEA to view workspace data.';
  let statusKind = '';
  let initTimer;

  const tr = (label) => /^zh(?:-|$)/i.test(locale) ? (zh[label] || label) : label;
  const text = (value) => typeof value === 'string' ? value : '';
  const list = (value) => Array.isArray(value) ? value.filter((item) => item != null) : [];
  const enabled = (value) => value === true || value === 'true';

  function element(tag, content, className) {
    const node = document.createElement(tag);
    if (content) node.textContent = content;
    if (className) node.className = className;
    return node;
  }

  function actionKey(type, target = '', mode = '') {
    return JSON.stringify([type, target, mode]);
  }

  function action(label, message, primary = false) {
    const node = element('button', tr(label), primary ? 'primary' : '');
    node.type = 'button';
    node.dataset.action = message.type;
    if ('projectPath' in message) node.dataset.projectPath = message.projectPath;
    if ('path' in message) node.dataset.path = message.path;
    if ('mode' in message) node.dataset.mode = message.mode;
    if ('pid' in message) node.dataset.pid = String(message.pid);
    return node;
  }

  function messageFor(button) {
    const { action: type, projectPath, path, mode, pid } = button.dataset;
    const message = { type };
    if (projectPath !== undefined) message.projectPath = projectPath;
    if (path !== undefined) message.path = path;
    if (mode !== undefined) message.mode = mode;
    if (pid !== undefined) message.pid = Number(pid);
    return message;
  }

  const keyFor = (message) => actionKey(message.type, message.projectPath ?? message.path ?? message.pid ?? '', message.mode);

  function syncButtons() {
    for (const button of main.querySelectorAll('[data-action]')) {
      button.setAttribute('aria-disabled', String(!host || pending.has(keyFor(messageFor(button)))));
    }
  }

  function showStatus() {
    const node = byId('status');
    node.textContent = tr(status);
    node.hidden = !status;
    node.dataset.state = statusKind;
  }

  function showError(detail) {
    const next = tr('Check the OpenIDEA output for details and try again.');
    byId('error-message').textContent = detail ? `${detail}\n${next}` : next;
    if (!dialog.open) dialog.showModal();
  }

  function card(name, badges, metadata, actions = []) {
    const node = element('li', '', 'entry');
    const line = element('div', '', 'line');
    line.append(element('h3', name));
    for (const [label, warning] of badges) {
      if (label) line.append(element('span', label, warning ? 'badge warning' : 'badge'));
    }
    node.append(line);
    for (const row of metadata.filter(Boolean)) node.append(element('p', row, 'meta'));
    if (actions.length) {
      const row = element('div', '', 'actions');
      row.append(...actions);
      node.append(row);
    }
    return node;
  }

  function showList(id, cards, empty) {
    const node = byId(id);
    const count = byId(`${id}-count`);
    const loaded = snapshot[id] !== null;
    if (count) count.textContent = loaded ? String(cards.length) : '';
    if (!cards.length) {
      node.replaceChildren(...(loaded ? [element('p', tr(empty), 'empty')] : []));
      return;
    }
    const entries = element('ul');
    entries.append(...cards);
    node.replaceChildren(entries);
  }

  function renderProjects() {
    const cards = list(snapshot.projects).flatMap((project) => {
      const projectPath = text(project.projectPath || project.path);
      if (!projectPath) return [];
      const badges = [[text(project.targetFramework)], [enabled(project.use64BitIisExpress) ? 'x64' : 'x86']];
      if (enabled(project.hasBeforeBuildTransform)) badges.push([tr('BeforeBuild can transform Web.config'), true]);
      return [card(text(project.name) || projectPath.split(/[\\/]/).pop(), badges, [projectPath, text(project.iisUrl || project.iisURL)], [
        action('Create/Update Run Config', { type: 'upsert-config', projectPath }, true),
        action('Safe Build', { type: 'build', projectPath, mode: 'safe' }),
        action('Full Build', { type: 'build', projectPath, mode: 'full' }),
        action('Clean', { type: 'build', projectPath, mode: 'clean' }),
        action('Rebuild', { type: 'build', projectPath, mode: 'rebuild' }),
        action('Open .csproj', { type: 'open-file', path: projectPath }),
      ])];
    });
    showList('projects', cards, 'No WebForms projects found. Scan the workspace after opening a solution directory.');
  }

  function formatBinding(binding) {
    if (typeof binding === 'string') return binding;
    return [text(binding.protocol), text(binding.bindingInformation || binding.address || binding.url)].filter(Boolean).join(' · ');
  }

  function renderSites() {
    const cards = list(snapshot.sites).flatMap((site) => {
      const name = text(site.name || site.siteName);
      if (!name) return [];
      const badges = enabled(site.physicalPathMismatch) ? [[tr('Stale physical path'), true]] : [];
      const bindings = list(site.bindings).map(formatBinding).filter(Boolean);
      return [card(name, badges, [text(site.physicalPath), ...(bindings.length ? bindings : [tr('No bindings reported.')])])];
    });
    showList('sites', cards, 'No sites found in applicationhost.config.');
  }

  function renderProcesses() {
    const cards = list(snapshot.processes).flatMap((process) => {
      const pid = Number(process.pid);
      if (!Number.isSafeInteger(pid) || pid <= 0) return [];
      const badges = [[`PID ${pid}`], [text(process.bitness)]];
      if (enabled(process.isElevatedRequired)) badges.push([tr('Admin required'), true]);
      const appPool = text(process.appPool);
      return [card(text(process.name) || `PID ${pid}`, badges, [text(process.site), appPool && `${tr('App Pool')} · ${appPool}`], [
        action('Attach', { type: 'attach-pid', pid }),
      ])];
    });
    showList('processes', cards, 'No attachable processes found. Start IIS Express and refresh this list.');
  }

  function toolText(entry) {
    if (typeof entry === 'string') return entry;
    if (entry === true) return tr('Detected');
    if (!entry || typeof entry !== 'object') return '';
    return [text(entry.displayName || entry.name || entry.version), text(entry.path || entry.msbuildPath)].filter(Boolean).join(' · ');
  }

  function renderHealth() {
    const node = byId('health');
    const env = snapshot.env;
    if (!env) {
      node.replaceChildren(element('p', tr('Run a health check to detect development tools.'), 'empty'));
      return;
    }
    const summary = element('dl', '', 'health-list');
    const rows = [
      ['netfxdbg version', env.netfxdbgVersion],
      ['Visual Studio MSBuild', env.msbuilds],
      ['IIS Express x86', env.iisExpressX86 ?? env.iisExpress?.x86],
      ['IIS Express x64', env.iisExpressX64 ?? env.iisExpress?.x64],
      ['.NET Framework 4.x Reference Assemblies', env.referenceAssemblies ?? env.frameworks],
      ['Roslyn BuildHost-net472', env.roslyn?.buildHostNet472Found ? (env.roslyn.buildHostNet472Path || true) : false],
      ['.NET SDKs', env.roslyn?.dotnetSdks],
    ];
    for (const [title, value] of rows) {
      const items = (Array.isArray(value) ? value : [value]).map(toolText).filter(Boolean);
      const values = element('ul');
      const entries = items.length ? items : [tr(value === undefined ? 'Not reported' : 'Not detected')];
      values.append(...entries.map((item) => element('li', item, 'meta')));
      const definition = element('dd');
      definition.append(values);
      summary.append(element('dt', tr(title)), definition);
    }
    const issues = [];
    if (env.debuggerError) issues.push(env.debuggerError);
    if (!env.netfxdbgVersion) issues.push(tr('Install netfxdbg 0.4.0 or later using debugger/scripts/install-local.ps1, then restart OpenIDEA.'));
    if (!list(env.msbuilds).some((build) => build.hasWebTargets === true)) {
      issues.push(tr('In Visual Studio Installer, select ASP.NET and web development.'));
    }
    if (!env.roslyn?.buildHostNet472Found || !list(env.roslyn?.dotnetSdks).some((sdk) => /^10\./.test(sdk))) {
      issues.push(tr('Install Roslyn in OpenIDEA Settings → Languages and frameworks → Language servers, and install the .NET 10 SDK.'));
    }
    const installedFrameworks = list(env.frameworks).length ? env.frameworks : env.referenceAssemblies;
    const frameworks = list(installedFrameworks).map((entry) => text(typeof entry === 'string' ? entry : entry.version).replace(/^v/i, '').toLowerCase());
    for (const project of list(snapshot.projects)) {
      const version = text(project.targetFramework).replace(/^v/i, '');
      const name = text(project.name);
      if (version && !frameworks.includes(version.toLowerCase())) {
        issues.push(`${name} — ${tr('Missing targeting pack')} v${version}. ${tr('Install the matching Targeting Pack or')} Microsoft.NETFramework.ReferenceAssemblies.net${version.replaceAll('.', '')}.`);
      }
      const x64 = enabled(project.use64BitIisExpress);
      const executable = x64 ? (env.iisExpressX64 ?? env.iisExpress?.x64) : (env.iisExpressX86 ?? env.iisExpress?.x86);
      if (!toolText(executable)) issues.push(`${name} — ${tr('Required IIS Express executable is missing')} (${x64 ? 'x64' : 'x86'}).`);
    }
    const warnings = element('ul');
    warnings.append(...issues.map((issue) => element('li', issue, 'meta')));
    node.replaceChildren(summary, warnings);
  }

  function render() {
    const active = document.activeElement;
    const focusedAction = active?.dataset.action ? keyFor(messageFor(active)) : null;
    document.documentElement.lang = /^zh(?:-|$)/i.test(locale) ? 'zh-CN' : 'en';
    for (const node of document.querySelectorAll('[data-text]')) node.textContent = tr(node.dataset.text);
    for (const node of document.querySelectorAll('[data-label]')) node.setAttribute('aria-label', tr(node.dataset.label));
    renderProjects();
    renderSites();
    renderProcesses();
    renderHealth();
    showStatus();
    syncButtons();
    if (focusedAction && !active.isConnected) {
      [...main.querySelectorAll('[data-action]')].find((button) => keyFor(messageFor(button)) === focusedAction)?.focus();
    }
  }

  function finish(key, ok, detail) {
    clearTimeout(pending.get(key)?.timer);
    pending.delete(key);
    status = pending.size ? 'Waiting for OpenIDEA…' : ok ? 'Action completed.' : '';
    statusKind = ok && !pending.size ? 'success' : '';
    showStatus();
    syncButtons();
    if (!ok) showError(detail);
  }

  main.addEventListener('click', (event) => {
    const button = event.target.closest('button[data-action]');
    if (!host || !button || button.getAttribute('aria-disabled') === 'true') return;
    const message = messageFor(button);
    const key = keyFor(message);
    pending.set(key, {
      type: message.type,
      timer: setTimeout(() => {
        const detail = tr('OpenIDEA did not confirm the result. Check the IDE output before trying again.');
        if (updateField[message.type]) finish(key, false, detail);
        else {
          status = 'OpenIDEA did not confirm the result. Check the IDE output before trying again.';
          statusKind = 'error';
          showStatus();
          showError(detail);
        }
      }, 20000),
    });
    status = 'Waiting for OpenIDEA…';
    statusKind = '';
    showStatus();
    syncButtons();
    try {
      host.postMessage(JSON.stringify(message));
    } catch (error) {
      finish(key, false, text(error?.message));
    }
  });

  function receive(raw) {
    let message;
    try {
      message = typeof raw === 'string' ? JSON.parse(raw) : raw;
    } catch {
      return;
    }
    if (message?.type === 'panel-state') {
      clearTimeout(initTimer);
      if (message.locale) locale = text(message.locale) || locale;
      if (status === 'Waiting for workspace data…') status = '';
      for (const field of Object.keys(snapshot)) {
        if (field in message) snapshot[field] = message[field];
      }
      if (message.error) {
        status = '';
        statusKind = 'error';
        render();
        showError(text(message.error));
        return;
      }
      for (const [key, request] of pending) {
        if (updateField[request.type] in message) finish(key, true);
      }
      render();
    } else if (message?.type === 'panel-result' && typeof message.ok === 'boolean') {
      const key = keyFor({ ...message, type: message.action });
      if (pending.has(key)) finish(key, message.ok, text(message.error));
    }
  }

  render();
  if (host) {
    host.onMessage(receive);
    initTimer = setTimeout(() => {
      status = 'OpenIDEA did not confirm the result. Check the IDE output before trying again.';
      statusKind = 'error';
      showStatus();
      showError(tr(status));
    }, 10000);
    try {
      host.postMessage(JSON.stringify({ type: 'panel-init' }));
    } catch (error) {
      initFailed(error);
    }
  }

  function initFailed(error) {
    clearTimeout(initTimer);
    status = '';
    showStatus();
    showError(text(error?.message));
  }
})();
