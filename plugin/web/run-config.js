(() => {
  'use strict';

  const zh = {
    'IIS Express Run Configuration': 'IIS Express 运行配置',
    'Web Project (.csproj)': 'Web 项目（.csproj）',
    'Discovered projects': '已发现的项目',
    'Project file path': '项目文件路径',
    "This project's BeforeBuild hook can transform Web.config. Use Safe Build to skip the hook.": '此项目的 BeforeBuild 钩子可能改写 Web.config。使用安全编译可跳过该钩子。',
    'Launch Mode': '启动模式',
    'Launch using': '启动方式',
    'Direct Directory + Port': '直接目录 + 端口',
    'applicationhost.config Site': 'applicationhost.config 站点',
    'Attach to Process': '附加到进程',
    'Process ID (PID)': '进程 ID（PID）',
    'Enter a valid process ID to attach.': '请输入有效的进程 ID。',
    'CLR version': 'CLR 版本',
    'Web project directory': 'Web 项目目录',
    'IIS Express port (1–65535)': 'IIS Express 端口（1–65535）',
    'Allow LAN access': '允许局域网访问',
    'Local IPv4 address': '本机 IPv4 地址',
    'Detected network adapters': '检测到的网卡',
    'Detect again': '重新检测',
    'Detecting local IPv4 addresses…': '正在检测本机 IPv4 地址…',
    'Choose the adapter connected to the same network as the other device.': '请选择与其他设备处在同一网络的网卡。',
    'Select an IPv4 address': '选择 IPv4 地址',
    'The saved IPv4 address was not detected. Select a current address or enter it manually.': '未检测到已保存的 IPv4 地址。请选择当前地址，或手动填写。',
    'No LAN IPv4 address was detected. Check your network connection or enter the address manually.': '未检测到可用的局域网 IPv4。请检查网络连接，或手动填写地址。',
    'Allow ipconfig.exe in the WebForms plugin permissions and detect again, or enter the IPv4 address manually.': '请在 WebForms 插件权限中允许 ipconfig.exe 后重新检测，也可以手动填写 IPv4。',
    'Could not detect local IPv4 addresses. Detect again or enter the address manually.': '无法检测本机 IPv4。请重新检测，或手动填写地址。',
    'Address for other devices': '同网设备访问地址',
    'Copy address': '复制地址',
    'Address copied.': '地址已复制。',
    'Could not copy the address automatically. Press Ctrl+C to copy the selected address.': '无法自动复制地址。已选中地址，请按 Ctrl+C 复制。',
    'Enter a valid IPv4 address for your network adapter.': '请输入有效的本机网卡 IPv4 地址。',
    'IIS Express config generated at launch': '启动时生成 IIS Express 配置',
    'applicationhost.config path': 'applicationhost.config 路径',
    'Discovered sites': '已发现的站点',
    'Site name': '站点名称',
    'This site points to a different directory.': '此站点指向其他目录。',
    'Configured physical path': '配置中的物理路径',
    'Current project directory': '当前项目目录',
    'Switch to Directory + Port Mode': '切换到目录 + 端口模式',
    'IIS Express Bitness': 'IIS Express 位数',
    Auto: '自动',
    'Output encoding': '输出编码',
    Default: '默认',
    'Select GBK if Chinese IIS Express logs are garbled.': '如果 IIS Express 中文日志乱码，可选择 GBK。',
    'project setting not detected': '未检测到项目位数设置',
    'Before Launch Build': '启动前编译',
    'Build mode': '编译模式',
    'Safe Build (Recommended)': '安全编译（推荐）',
    'Full Build': '完整编译',
    'Skip Build': '跳过编译',
    'Use existing build output.': '使用已有编译产物。',
    'Build configuration': '编译配置',
    'MSBuild path override': 'MSBuild 路径覆盖',
    'Detect Visual Studio MSBuild': '自动检测 Visual Studio MSBuild',
    'Browser & Startup': '浏览器与起始页',
    'Open browser after launch': '启动后打开浏览器',
    'Start URL or relative path': '起始网址或相对路径',
    'netfxdbg launch arguments': 'netfxdbg 启动参数',
    'Check the launch configuration': '检查启动配置',
    OK: '确定',
    'Select a project or enter a path': '选择项目或填写路径',
    'Select a site or enter its name': '选择站点或填写站点名称',
    'No projects found. Enter a project path.': '未发现项目，请填写项目文件路径。',
    'No matching sites. Enter a site name.': '未发现匹配的站点，请填写站点名称。',
    'Loading workspace projects and sites…': '正在加载工作区项目和站点…',
    'Workspace details did not arrive. Enter paths manually or reopen this configuration to retry.': '未收到工作区信息。请手动填写路径，或重新打开此配置以重试。',
    'Open this form from OpenIDEA Run/Debug Configurations.': '请从 OpenIDEA 的运行/调试配置打开此表单。',
    'The configuration could not be updated. Check your entries or reopen this configuration to retry.': '无法更新配置。请检查输入，或重新打开此配置以重试。',
    'Enter the Web Forms project (.csproj) path.': '请填写 Web Forms 项目（.csproj）路径。',
    'Enter the Web project directory.': '请填写 Web 项目目录。',
    'Enter a whole number from 1 to 65535.': '请输入 1 到 65535 之间的整数。',
    'Enter the applicationhost.config path.': '请填写 applicationhost.config 路径。',
    'Select or enter the IIS Express site name.': '请选择或填写 IIS Express 站点名称。',
    'Not set': '未设置',
  };
  const defaults = {
    projectPath: '', webDir: '', launchMode: 'directory', attachPid: '', appHostConfig: '', siteName: '',
    port: '', clrVersion: 'v4.0', bitness: 'auto', outputEncoding: 'default', buildMode: 'safe', configuration: 'Debug',
    msbuildPath: '', openBrowser: 'true', startPath: '/', allowLan: 'false', lanAddress: '',
  };
  const choices = {
    launchMode: ['directory', 'applicationhost', 'attach'], clrVersion: ['v4.0'], bitness: ['auto', 'x86', 'x64'],
    outputEncoding: ['default', 'gbk', 'utf-8'],
    allowLan: ['true', 'false'],
    buildMode: ['safe', 'full', 'none'], configuration: ['Debug', 'Release'], openBrowser: ['true', 'false'],
  };
  const targets = {
    safe: '/t:ResolveReferences;CoreCompile;CopyFilesToOutputDirectory',
    full: '/t:Build',
    none: 'Use existing build output.',
  };
  const required = {
    projectPath: 'Enter the Web Forms project (.csproj) path.',
    webDir: 'Enter the Web project directory.',
    port: 'Enter a whole number from 1 to 65535.',
    lanAddress: 'Enter a valid IPv4 address for your network adapter.',
    appHostConfig: 'Enter the applicationhost.config path.',
    siteName: 'Select or enter the IIS Express site name.',
    attachPid: 'Enter a valid process ID to attach.',
  };

  const byId = (id) => document.getElementById(id);
  const host = window.openidea;
  const form = byId('config');
  const dialog = byId('error-dialog');
  const controls = Object.fromEntries(Object.keys(defaults).map((key) => [key, byId(key)]));
  const text = (value) => typeof value === 'string' ? value : '';
  const list = (value) => Array.isArray(value) ? value.filter((item) => item && typeof item === 'object') : [];
  const pathKey = (value) => text(value).trim().replaceAll('\\', '/').replace(/\/+$/, '').toLowerCase();
  const samePath = (a, b) => pathKey(a) === pathKey(b);
  const sameSiteName = (a, b) => text(a).trim().toLowerCase() === text(b).trim().toLowerCase();
  const projectPath = (project) => text(project.projectPath || project.path);
  const configPath = (site) => text(site.configPath || site.appHostConfig);
  const siteName = (site) => text(site.name || site.siteName);
  const flag = (value) => value === true || value === 'true';

  function validLanAddress(value) {
    const octets = value.split('.');
    const first = Number(octets[0]);
    return octets.length === 4 && octets.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
      && first >= 1 && first < 224 && first !== 127;
  }

  let locale = 'en';
  let state = { ...defaults };
  let projects = [];
  let sites = [];
  let env = {};
  let root;
  let configKey;
  let contextStatus = '';
  let contextTimer;
  let errors = {};
  let lastChecked = '';
  let lanCandidates = [];
  let lanStatus = '';
  let lanRequest;
  let lanTimer;
  let addressEdits = 0;
  const edited = new Set();

  const tr = (label) => /^zh(?:-|$)/i.test(locale) ? zh[label] || label : label;

  function translate() {
    document.documentElement.lang = /^zh(?:-|$)/i.test(locale) ? 'zh-CN' : 'en';
    document.title = tr('IIS Express Run Configuration');
    for (const node of document.querySelectorAll('[data-text]')) node.textContent = tr(node.dataset.text);
    for (const node of document.querySelectorAll('[data-placeholder]')) node.placeholder = tr(node.dataset.placeholder);
  }

  function currentProject() {
    return state.projectPath.trim() && projects.find((project) => samePath(projectPath(project), state.projectPath));
  }

  function directoryOf(path) {
    const cut = Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/'));
    if (cut < 0) return '';
    return path.slice(0, cut === 0 || (cut === 2 && path[1] === ':') ? cut + 1 : cut);
  }

  function iisPort(project) {
    try {
      const url = new URL(text(project?.iisUrl || project?.iisURL).trim());
      if (url.protocol === 'http:') return url.port || '80';
      if (url.protocol === 'https:') return url.port || '443';
    } catch {
      // Projects may omit IISUrl. Leave the port available for manual entry.
    }
    return '';
  }

  function populateProjectDefaults(replace) {
    const project = currentProject();
    const directory = text(project?.webDir || project?.projectDir) || directoryOf(state.projectPath.trim());
    if (replace || (!state.webDir && !edited.has('webDir'))) state.webDir = directory;
    if (replace || (!state.port && !edited.has('port'))) state.port = iisPort(project);
  }

  function projectChanged() {
    edited.delete('webDir');
    edited.delete('port');
    populateProjectDefaults(true);
  }

  function setOptions(select, entries, placeholder, selected) {
    select.replaceChildren(new Option(tr(placeholder), ''));
    for (const [value, label] of entries) select.add(new Option(label, value));
    select.value = selected || '';
  }

  function matchingSites() {
    return sites.filter((site) => siteName(site) && (!state.appHostConfig.trim() || samePath(configPath(site), state.appHostConfig)));
  }

  function renderChoices() {
    const project = currentProject();
    const found = projects.filter(projectPath).map((item) => {
      const arch = flag(item.use64BitIisExpress) ? 'x64' : 'x86';
      return [projectPath(item), [item.name || projectPath(item), item.targetFramework, arch].filter(Boolean).join(' · ')];
    });
    setOptions(byId('project-choice'), found, found.length || contextStatus ? 'Select a project or enter a path' : 'No projects found. Enter a project path.', project && projectPath(project));

    const candidates = matchingSites();
    const index = candidates.findIndex((site) => sameSiteName(siteName(site), state.siteName));
    setOptions(byId('site-choice'), candidates.map((site, position) => [String(position),
      [siteName(site), state.appHostConfig.trim() ? '' : configPath(site)].filter(Boolean).join(' · ')]),
    candidates.length || contextStatus ? 'Select a site or enter its name' : 'No matching sites. Enter a site name.', index < 0 ? '' : String(index));
    const configs = [...new Set(sites.map(configPath).filter(Boolean))];
    byId('config-paths').replaceChildren(...configs.map((path) => new Option(path, path)));
    const builds = Array.isArray(env.msbuilds) ? env.msbuilds : [];
    byId('msbuild-paths').replaceChildren(...builds.flatMap((entry) => {
      const path = text(typeof entry === 'string' ? entry : entry?.path || entry?.msbuildPath);
      return path ? [new Option(text(entry?.displayName || entry?.name || entry?.version) || path, path)] : [];
    }));
  }

  function writeControls() {
    for (const [key, control] of Object.entries(controls)) {
      if (control.type === 'checkbox') control.checked = state[key] === 'true';
      else if (control.value !== state[key]) control.value = state[key];
    }
  }

  function render() {
    const project = currentProject();
    const direct = state.launchMode === 'directory';
    const lan = direct && flag(state.allowLan);
    const attach = state.launchMode === 'attach';
    const site = matchingSites().find((item) => sameSiteName(siteName(item), state.siteName));
    const mismatch = state.launchMode === 'applicationhost' && flag(site?.physicalPathMismatch);
    const use64 = project?.use64BitIisExpress;
    const resolved = state.bitness === 'auto' ? flag(use64) ? 'x64' : 'x86' : state.bitness;

    byId('connection').textContent = tr(contextStatus);
    byId('connection').hidden = !contextStatus;
    for (const node of form.querySelectorAll('[data-iis]')) node.hidden = attach;
    byId('attach-fields').hidden = !attach;
    byId('directory-fields').hidden = !direct;
    byId('lan-fields').hidden = !direct;
    byId('lan-address-field').hidden = !lan;
    byId('lan-adapter-field').hidden = lanCandidates.length === 0;
    setOptions(byId('lan-adapter'), lanCandidates.map(({ address, adapter }) =>
      [address, adapter ? `${adapter} · ${address}` : address]), 'Select an IPv4 address', state.lanAddress.trim());
    byId('detect-lan').disabled = Boolean(lanRequest) || !host?.runConfig;
    byId('detect-lan-status').textContent = tr(lanStatus);
    byId('apphost-fields').hidden = direct || attach;
    byId('transform-warning').hidden = !flag(project?.hasBeforeBuildTransform);
    byId('stale-warning').hidden = !mismatch;
    byId('stale-path').textContent = text(site?.physicalPath) || tr('Not set');
    byId('current-path').textContent = text(project?.webDir || project?.projectDir) || text(site?.expectedDir) || directoryOf(state.projectPath.trim()) || state.webDir.trim() || tr('Not set');
    byId('bitness-hint').textContent = state.bitness === 'auto'
      ? `${tr('Auto')} → ${resolved} (${use64 == null ? tr('project setting not detected') : `Use64BitIISExpress=${flag(use64)}`})`
      : resolved;
    byId('build-target').textContent = tr(targets[state.buildMode]);

    const params = { ...Object.fromEntries(Object.entries(state).map(([key, value]) => [key, value.trim()])), resolvedBitness: resolved };
    if (attach) params.buildMode = 'none';
    const args = attach ? ['attach', '--pid', params.attachPid] : ['run', '--bitness', resolved,
      ...(lan ? ['--config', `<${tr('IIS Express config generated at launch')}>`, '--site', 'OpenIDEA-LAN']
        : direct ? ['--path', params.webDir, '--port', params.port] : ['--config', params.appHostConfig, '--site', params.siteName]),
      '--clr', params.clrVersion,
      ...(params.outputEncoding === 'default' ? [] : ['--output-encoding', params.outputEncoding])];
    // Display a program plus argv, quoting values for readability without shell evaluation.
    byId('preview').value = ['netfxdbg', ...args.map((arg) => /^[\w./:\\-]+$/.test(arg) ? arg : JSON.stringify(arg))].join(' ');

    errors = {};
    if (attach) {
      if (!/^\d{1,10}$/.test(params.attachPid) || Number(params.attachPid) < 1 || Number(params.attachPid) > 4294967295) errors.attachPid = tr(required.attachPid);
    } else if (direct) {
      if (!params.webDir) errors.webDir = tr(required.webDir);
      if (!/^\d{1,5}$/.test(params.port) || Number(params.port) < 1 || Number(params.port) > 65535) errors.port = tr(required.port);
      if (lan && !validLanAddress(params.lanAddress)) errors.lanAddress = tr(required.lanAddress);
    } else {
      if (!params.appHostConfig) errors.appHostConfig = tr(required.appHostConfig);
      if (!params.siteName) errors.siteName = tr(required.siteName);
    }
    if (params.buildMode !== 'none' && !params.projectPath) errors.projectPath = tr(required.projectPath);
    const address = byId('lan-url');
    const start = /^https?:\/\//i.test(params.startPath) ? '/' : '/' + params.startPath.replace(/^\/+/, '');
    const lanUrl = lan && !errors.lanAddress && !errors.port ? `http://${params.lanAddress}:${Number(params.port)}${start}` : '';
    if (address.value !== lanUrl) byId('copy-lan-status').textContent = '';
    address.value = lanUrl;
    byId('lan-url-field').hidden = !lanUrl;
    for (const key of Object.keys(required)) {
      const error = byId(`${key}-error`);
      error.textContent = errors[key] || '';
      error.hidden = !(errors[key] && edited.has(key));
      controls[key].setAttribute('aria-invalid', String(!error.hidden));
    }
    return { command: 'netfxdbg', debugAdapter: 'netfxdbg', args, cwd: attach ? null : params.webDir || null, params };
  }

  function showError(message) {
    byId('error-message').textContent = message;
    if (!dialog.open) dialog.showModal();
  }

  async function refresh({ patch = false, committed = [] } = {}) {
    writeControls();
    renderChoices();
    const draft = render();
    try {
      await Promise.all([
        host?.runConfig?.setErrors(errors),
        patch ? host?.runConfig?.patch(draft) : undefined,
      ]);
    } catch (error) {
      showError([tr('The configuration could not be updated. Check your entries or reopen this configuration to retry.'), error?.message].filter(Boolean).join('\n'));
      return;
    }
    const messages = committed.map((key) => errors[key]).filter(Boolean);
    if (messages.length) showError(messages.join('\n'));
  }

  function requestContext(projectRoot) {
    clearTimeout(contextTimer);
    contextStatus = 'Loading workspace projects and sites…';
    contextTimer = setTimeout(() => {
      contextStatus = 'Workspace details did not arrive. Enter paths manually or reopen this configuration to retry.';
      const status = byId('connection');
      status.textContent = tr(contextStatus);
      status.hidden = false;
    }, 10000);
    host.postMessage(JSON.stringify({ type: 'request-context', projectRoot }));
  }

  function resetDetection() {
    clearTimeout(lanTimer);
    lanRequest = undefined;
    lanCandidates = [];
    lanStatus = '';
  }

  function detectLan() {
    if (!host?.runConfig || lanRequest || state.launchMode !== 'directory' || !flag(state.allowLan)) return;
    const requestId = globalThis.crypto.randomUUID?.() || Array.from(crypto.getRandomValues(new Uint32Array(4))).join('-');
    lanRequest = { id: requestId, edits: addressEdits };
    lanCandidates = [];
    lanStatus = 'Detecting local IPv4 addresses…';
    refresh();
    lanTimer = setTimeout(() => receiveLan({ requestId, result: { error: 'unavailable' } }), 10000);
    host.postMessage(JSON.stringify({ type: 'detect-lan-addresses', requestId }));
  }

  function receiveLan({ requestId, result }) {
    if (!lanRequest || lanRequest.id !== requestId) return;
    const canFill = addressEdits === lanRequest.edits && !state.lanAddress.trim();
    clearTimeout(lanTimer);
    lanRequest = undefined;
    lanCandidates = list(result?.addresses).filter(({ address }) => typeof address === 'string' && validLanAddress(address));
    if (lanCandidates.length === 1 && canFill) {
      state.lanAddress = lanCandidates[0].address;
      edited.delete('lanAddress');
    }
    if (!lanCandidates.length) {
      lanStatus = result?.error === 'permission'
        ? 'Allow ipconfig.exe in the WebForms plugin permissions and detect again, or enter the IPv4 address manually.'
        : result?.error ? 'Could not detect local IPv4 addresses. Detect again or enter the address manually.'
          : 'No LAN IPv4 address was detected. Check your network connection or enter the address manually.';
      showError(tr(lanStatus));
    } else if (state.lanAddress.trim() && !lanCandidates.some(({ address }) => address === state.lanAddress.trim())) {
      lanStatus = 'The saved IPv4 address was not detected. Select a current address or enter it manually.';
    } else {
      lanStatus = lanCandidates.length > 1 ? 'Choose the adapter connected to the same network as the other device.' : '';
    }
    refresh({ patch: lanCandidates.length === 1 && canFill });
  }

  function loadSnapshot(snapshot) {
    if (!snapshot || typeof snapshot !== 'object') return;
    const nextRoot = snapshot.projectRoot ?? null;
    const nextKey = JSON.stringify([nextRoot, snapshot.id, snapshot.template]);
    const changedConfig = configKey !== nextKey;
    if (changedConfig) {
      edited.clear();
      resetDetection();
      lastChecked = '';
      configKey = nextKey;
    }
    for (const [key, fallback] of Object.entries(defaults)) {
      const value = snapshot.params?.[key];
      state[key] = typeof value === 'string' && (!choices[key] || choices[key].includes(value)) ? value : fallback;
    }
    if (root !== nextRoot) {
      root = nextRoot;
      projects = [];
      sites = [];
      env = {};
      requestContext(root);
    }
    refresh();
    if (changedConfig) detectLan();
  }

  function receive(raw) {
    let message;
    try {
      message = typeof raw === 'string' ? JSON.parse(raw) : raw;
    } catch {
      return;
    }
    if (message?.type === 'lan-addresses') {
      receiveLan(message);
      return;
    }
    if (message?.type !== 'context' || ('projectRoot' in message && message.projectRoot !== root)) return;
    clearTimeout(contextTimer);
    contextStatus = '';
    projects = list(message.projects);
    sites = list(message.sites);
    env = message.env || {};
    locale = text(message.locale) || locale;
    translate();
    populateProjectDefaults(false);
    refresh({ patch: true });
  }

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    const invalid = Object.keys(errors);
    for (const key of invalid) edited.add(key);
    refresh({ committed: invalid });
  });

  byId('detect-lan').addEventListener('click', detectLan);
  byId('lan-adapter').addEventListener('change', (event) => {
    if (!event.target.value) return;
    addressEdits++;
    state.lanAddress = event.target.value;
    lanStatus = '';
    refresh({ patch: true });
  });

  byId('copy-lan-url').addEventListener('click', async () => {
    const address = byId('lan-url');
    try {
      await navigator.clipboard.writeText(address.value);
      byId('copy-lan-status').textContent = tr('Address copied.');
    } catch {
      address.focus();
      address.select();
      if (document.execCommand?.('copy')) {
        byId('copy-lan-status').textContent = tr('Address copied.');
      } else {
        showError(tr('Could not copy the address automatically. Press Ctrl+C to copy the selected address.'));
      }
    }
  });

  for (const [key, control] of Object.entries(controls)) {
    const isText = control.type === 'text';
    control.addEventListener(isText ? 'input' : 'change', () => {
      edited.add(key);
      state[key] = control.type === 'checkbox' ? String(control.checked) : control.value;
      if (key === 'lanAddress') {
        addressEdits++;
        if (!lanRequest) lanStatus = '';
      }
      if ((key === 'allowLan' || key === 'launchMode') && (state.launchMode !== 'directory' || !flag(state.allowLan))) {
        resetDetection();
      }
      if (key === 'projectPath') projectChanged();
      const modeFields = { directory: ['webDir', 'port'], applicationhost: ['appHostConfig', 'siteName'], attach: ['attachPid'] };
      const committed = key === 'launchMode' ? modeFields[state.launchMode] : [key];
      refresh({ patch: true, committed: isText ? [] : committed.filter((field) => edited.has(field)) });
      if (key === 'allowLan' || key === 'launchMode') detectLan();
    });
    if (isText && key in required) {
      if (key === 'lanAddress') {
        control.addEventListener('blur', (event) => {
          // Let users correct the address through detection or the adapter list.
          if (!state.lanAddress.trim() || event.relatedTarget?.closest('#lan-address-field, #allowLan, #launchMode')) return;
          if (errors.lanAddress) showError(errors.lanAddress);
        });
        continue;
      }
      control.addEventListener('change', () => {
        const stamp = JSON.stringify([key, state[key], errors[key]]);
        if (errors[key] && stamp !== lastChecked) showError(errors[key]);
        lastChecked = stamp;
      });
    }
  }

  byId('project-choice').addEventListener('change', (event) => {
    if (!event.target.value) return;
    state.projectPath = event.target.value;
    edited.add('projectPath');
    projectChanged();
    refresh({ patch: true });
  });
  byId('site-choice').addEventListener('change', (event) => {
    if (event.target.value === '') return;
    const site = matchingSites()[Number(event.target.value)];
    state.siteName = siteName(site);
    if (configPath(site)) state.appHostConfig = configPath(site);
    refresh({ patch: true });
  });
  byId('switch-directory').addEventListener('click', () => {
    state.launchMode = 'directory';
    populateProjectDefaults(false);
    refresh({ patch: true });
    controls.webDir.focus();
    detectLan();
  });

  translate();
  if (host?.runConfig) {
    host.onMessage(receive);
    let changed = false;
    host.runConfig.onChange((snapshot) => {
      changed = true;
      loadSnapshot(snapshot);
    });
    host.runConfig.get().then((snapshot) => {
      if (!changed) loadSnapshot(snapshot);
    }).catch((error) => {
      showError([tr('The configuration could not be updated. Check your entries or reopen this configuration to retry.'), error?.message].filter(Boolean).join('\n'));
    });
  } else {
    contextStatus = 'Open this form from OpenIDEA Run/Debug Configurations.';
    refresh();
  }
})();
