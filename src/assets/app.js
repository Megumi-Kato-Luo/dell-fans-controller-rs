(() => {
  "use strict";

  const I18N = {
    zh: {
      title: "戴尔服务器风扇控制",
      subtitle: "原生 IPMI over LAN 风扇控制",
      openIdrac: "打开 iDRAC 网页",
      settings: "设置",
      settingsTitle: "连接设置",
      settingsHost: "BMC 主机地址",
      settingsUser: "IPMI 用户名",
      settingsPassword: "IPMI 密码",
      settingsPasswordPlaceholderSaved: "已设置密码，留空保持不变",
      settingsPasswordPlaceholderNone: "输入 IPMI 密码",
      settingsSavePassword: "保存密码到配置文件（明文，Linux 权限 0600）",
      settingsCipher: "加密套件",
      settingsConfigPath: "配置文件：{path}",
      settingsPathMissing: "无法确定配置文件路径，设置仅在本次运行中生效。",
      settingsPinnedEnv: "由环境变量或命令行参数固定，无法在此修改。",
      settingsPasswordEnv: "密码由环境变量 DECFAN_PASSWORD 提供，优先级最高。",
      settingsLoadError: "配置文件问题：{msg}",
      settingsSaved: "设置已保存。",
      save: "保存",
      cancel: "取消",
      close: "关闭",
      notConfiguredBadge: "未配置",
      notConfiguredTitle: "尚未配置 BMC 连接",
      notConfiguredHint: "请点击右上角“设置”填写 BMC 主机地址、用户名和密码。",
      sensorsTitle: "传感器",
      sensorsHint: "温度、风扇、电压与电流读数，点击按钮手动刷新。",
      refresh: "立即刷新",
      loadingSensors: "正在读取传感器…",
      emptySensors: "没有可显示的传感器。",
      colName: "传感器",
      colReading: "读数",
      colUnit: "单位",
      colStatus: "状态",
      colFaultLow: "Fault下限",
      colWarnLow: "警告下限",
      colWarnHigh: "警告上限",
      colFaultHigh: "Fault上限",
      allTitle: "全部风扇转速 (%)",
      allHint: "对应原版“Set Fans Speed”：先关闭自动模式，再下发全组命令。",
      setAll: "设置全部风扇",
      autoTitle: "自动模式",
      autoHint: "让 BMC 重新接管全部风扇调速。",
      resetAuto: "恢复自动模式",
      presetsTitle: "风扇预设",
      presetsHint: "与原版相同的逐路序列：每路先关闭自动模式，再单独设置转速。",
      perFanTitle: "单路风扇转速 (%)",
      perFanHint: "Fan_1 至 Fan_6 逐路设置，每次都会先关闭自动模式。",
      fanLabel: "Fan_{n}",
      setFan: "应用",
      footer: "使用风险自负：风扇控制命令会通过局域网直接发送给 BMC。",
      working: "正在执行…",
      doneSetAll: "全部风扇已设置为 {p}%。",
      doneSetOne: "Fan_{n} 已设置为 {p}%。",
      doneReset: "已恢复为自动模式。",
      donePreset: "已应用预设：{name}。",
      sensorsRefreshed: "传感器已刷新。",
      errorPrefix: "操作失败：",
      unknownPreset: "未知预设",
      statusTitle: "ipmitool 状态缩写：ok=正常，nc=非临界，cr=临界，nr=不可恢复，na=不可用",
      presets: {
        silent: "静音模式",
        "one-left": "单节点模式（左）",
        "one-right": "单节点模式（右）",
        "two-eco": "双节点模式（节能）",
        "two-125w": "双节点模式（125W）"
      }
    },
    en: {
      title: "Dell Server Fan Control",
      subtitle: "Native IPMI over LAN fan control",
      openIdrac: "Open iDRAC Web Console",
      settings: "Settings",
      settingsTitle: "Connection Settings",
      settingsHost: "BMC Host",
      settingsUser: "IPMI User Name",
      settingsPassword: "IPMI Password",
      settingsPasswordPlaceholderSaved: "Password is set; leave blank to keep it",
      settingsPasswordPlaceholderNone: "Enter IPMI password",
      settingsSavePassword: "Save password to config file (plain text, mode 0600 on Linux)",
      settingsCipher: "Cipher Suite",
      settingsConfigPath: "Config file: {path}",
      settingsPathMissing: "Config file location is unavailable; settings apply to this run only.",
      settingsPinnedEnv: "Fixed by an environment variable or command-line flag; cannot be edited here.",
      settingsPasswordEnv: "Password is provided by DECFAN_PASSWORD and takes precedence.",
      settingsLoadError: "Config file problem: {msg}",
      settingsSaved: "Settings saved.",
      save: "Save",
      cancel: "Cancel",
      close: "Close",
      notConfiguredBadge: "Not configured",
      notConfiguredTitle: "BMC connection is not configured",
      notConfiguredHint: "Click “Settings” in the top bar to enter the BMC host, user name and password.",
      sensorsTitle: "Sensors",
      sensorsHint: "Temperature, fan, voltage and current readings. Refresh manually with the button.",
      refresh: "Refresh Now",
      loadingSensors: "Reading sensors…",
      emptySensors: "No sensors to display.",
      colName: "Sensor",
      colReading: "Reading",
      colUnit: "Unit",
      colStatus: "Status",
      colFaultLow: "Fault Low",
      colWarnLow: "Warn Low",
      colWarnHigh: "Warn High",
      colFaultHigh: "Fault High",
      allTitle: "All Fans Speed (%)",
      allHint: "Matches the original “Set Fans Speed”: disable automatic mode, then send the all-fans command.",
      setAll: "Set Fans Speed",
      autoTitle: "Automatic Mode",
      autoHint: "Let the BMC take over fan control again.",
      resetAuto: "Reset to Auto Mode",
      presetsTitle: "Fan Presets",
      presetsHint: "Same per-fan sequence as the original tool: each fan gets its own command.",
      perFanTitle: "Per-Fan Speed (%)",
      perFanHint: "Fan_1 to Fan_6, each applied individually after disabling automatic mode.",
      fanLabel: "Fan_{n}",
      setFan: "Apply",
      footer: "Use at your own risk. Fan control commands are sent directly to the BMC over the LAN.",
      working: "Working…",
      doneSetAll: "All fans set to {p}%.",
      doneSetOne: "Fan_{n} set to {p}%.",
      doneReset: "Automatic mode restored.",
      donePreset: "Preset applied: {name}.",
      sensorsRefreshed: "Sensors refreshed.",
      errorPrefix: "Operation failed: ",
      unknownPreset: "Unknown preset",
      statusTitle: "ipmitool status codes: ok=normal, nc=non-critical, cr=critical, nr=non-recoverable, na=unavailable",
      presets: {
        silent: "Silent Mode",
        "one-left": "One Node Mode (L)",
        "one-right": "One Node Mode (R)",
        "two-eco": "Two Node Mode (ECO)",
        "two-125w": "Two Node Mode (125W)"
      }
    }
  };

  const app = {
    lang: "en",
    info: null,
    settings: null,
    sensors: [],
    sensorState: "idle",
    sensorError: "",
    busy: false,
    settingsBusy: false,
    allSpeed: 30,
    fanSpeeds: [20, 20, 20, 20, 20, 20],
    toastTimer: 0
  };

  const $ = (id) => document.getElementById(id);

  function t(key, vars) {
    const table = I18N[app.lang] || I18N.en;
    let text = table[key];
    if (text === undefined) {
      text = I18N.en[key] !== undefined ? I18N.en[key] : key;
    }
    if (vars) {
      for (const [name, value] of Object.entries(vars)) {
        text = text.replaceAll(`{${name}}`, String(value));
      }
    }
    return text;
  }

  function presetName(preset) {
    const table = I18N[app.lang] || I18N.en;
    return (table.presets && table.presets[preset.key]) || preset.label || preset.key;
  }

  async function api(url, options = {}) {
    const init = { method: options.method || "GET", headers: {} };
    if (options.body !== undefined) {
      init.headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(options.body);
    }
    const response = await fetch(url, init);
    let data = null;
    try {
      data = await response.json();
    } catch (_err) {
      data = null;
    }
    if (!response.ok) {
      const message =
        (data && (data.error || data.message)) ||
        `${response.status} ${response.statusText || "request failed"}`;
      throw new Error(message);
    }
    return data;
  }

  function showToast(message, kind) {
    const toast = $("toast");
    toast.textContent = message;
    toast.className = `toast show ${kind || ""}`.trim();
    window.clearTimeout(app.toastTimer);
    app.toastTimer = window.setTimeout(() => {
      toast.className = "toast";
    }, 5000);
  }

  function setBusy(busy) {
    app.busy = busy;
    document.querySelectorAll("button, input[type='range']").forEach((el) => {
      if (el.closest("#settingsOverlay") || el.id === "langToggle" || el.id === "settingsBtn") {
        return;
      }
      el.disabled = busy;
    });
    if (!busy) {
      renderInfo();
    }
  }

  async function withBusy(action) {
    if (app.busy) {
      return;
    }
    setBusy(true);
    try {
      await action();
    } catch (err) {
      showToast(t("errorPrefix") + (err && err.message ? err.message : String(err)), "error");
    } finally {
      setBusy(false);
    }
  }

  function renderStaticText() {
    document.documentElement.lang = app.lang === "zh" ? "zh-CN" : "en";
    document.title = `decfan — ${t("title")}`;
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      el.textContent = t(el.dataset.i18n);
    });
    $("langToggle").textContent = app.lang === "zh" ? "English" : "中文";
    $("settingsClose").setAttribute("aria-label", t("close"));
  }

  function isConfigured() {
    return !!(app.info && app.info.configured);
  }

  function renderInfo() {
    const info = app.info;
    if (!info) {
      return;
    }
    const badge = $("hostBadge");
    if (info.configured && info.host) {
      badge.textContent = info.host;
      badge.title = info.idrac_url || info.host;
    } else {
      badge.textContent = t("notConfiguredBadge");
      badge.title = t("notConfiguredTitle");
    }
    $("openIdrac").disabled = app.busy || !info.idrac_url;
    $("refreshBtn").disabled = app.busy || !info.configured;
  }

  function renderSettings(fillValues = true) {
    const s = app.settings;
    if (!s) {
      return;
    }
    if (fillValues) {
      $("setHost").value = s.host || "";
      $("setUser").value = s.username || "";
      $("setCipher").value = String(s.cipher_suite || 3);
    }
    $("setHost").disabled = !!s.host_pinned;
    $("setHostNote").textContent = s.host_pinned ? t("settingsPinnedEnv") : "";

    $("setUser").disabled = !!s.username_pinned;
    $("setUserNote").textContent = s.username_pinned ? t("settingsPinnedEnv") : "";

    $("setCipher").disabled = !!s.cipher_suite_pinned;
    $("setCipherNote").textContent = s.cipher_suite_pinned ? t("settingsPinnedEnv") : "";

    const pw = $("setPassword");
    pw.disabled = !!s.password_from_env;
    pw.placeholder = s.has_password
      ? t("settingsPasswordPlaceholderSaved")
      : t("settingsPasswordPlaceholderNone");
    $("setSavePassword").checked = !!s.password_saved;
    $("setSavePassword").disabled = !!s.password_from_env;
    $("setPasswordNote").textContent = s.password_from_env ? t("settingsPasswordEnv") : "";

    $("setConfigPath").textContent = s.config_path
      ? t("settingsConfigPath", { path: s.config_path })
      : t("settingsPathMissing");

    const warning = $("settingsWarning");
    if (s.load_error) {
      warning.textContent = t("settingsLoadError", { msg: s.load_error });
      warning.hidden = false;
    } else {
      warning.textContent = "";
      warning.hidden = true;
    }
    $("settingsSave").disabled = app.settingsBusy;
  }

  async function openSettings() {
    try {
      app.settings = await api("/api/settings");
    } catch (err) {
      showToast(t("errorPrefix") + (err && err.message ? err.message : String(err)), "error");
      return;
    }
    $("setPassword").value = "";
    renderSettings();
    $("settingsOverlay").hidden = false;
    const focusTarget = app.settings.host_pinned ? $("setUser") : $("setHost");
    if (focusTarget && !focusTarget.disabled) {
      window.setTimeout(() => focusTarget.focus(), 0);
    }
  }

  function closeSettings() {
    $("settingsOverlay").hidden = true;
    $("setPassword").value = "";
  }

  async function saveSettings(event) {
    if (event) {
      event.preventDefault();
    }
    if (app.settingsBusy) {
      return;
    }
    const body = {
      host: $("setHost").value.trim(),
      username: $("setUser").value.trim(),
      cipher_suite: Number($("setCipher").value),
      save_password: $("setSavePassword").checked
    };
    const password = $("setPassword").value;
    if (password) {
      body.password = password;
    }
    app.settingsBusy = true;
    $("settingsSave").disabled = true;
    try {
      app.settings = await api("/api/settings", { method: "POST", body });
      closeSettings();
      showToast(t("settingsSaved"), "ok");
      await loadInfo();
      if (app.info && app.info.configured) {
        await refreshSensors(false);
      } else {
        app.sensors = [];
        app.sensorState = "unconfigured";
        renderSensors();
      }
    } catch (err) {
      const message = err && err.message ? err.message : String(err);
      const warning = $("settingsWarning");
      warning.textContent = `${t("errorPrefix")}${message}`;
      warning.hidden = false;
      showToast(t("errorPrefix") + message, "error");
    } finally {
      app.settingsBusy = false;
      $("settingsSave").disabled = false;
    }
  }

  async function loadInfo() {
    const info = await api("/api/info");
    app.info = info;
    app.lang = info.lang === "zh" ? "zh" : "en";
    renderAll();
    return info;
  }

  function renderPresets() {
    const container = $("presetList");
    container.replaceChildren();
    if (!app.info) {
      return;
    }
    for (const preset of app.info.presets) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "btn preset-btn";
      button.disabled = app.busy || !isConfigured();

      const title = document.createElement("strong");
      title.textContent = presetName(preset);
      const speeds = document.createElement("small");
      speeds.textContent = `${preset.speeds.join(" / ")} %`;

      button.append(title, speeds);
      button.addEventListener("click", () => applyPreset(preset));
      container.append(button);
    }
  }

  function renderFans() {
    const container = $("fanList");
    container.replaceChildren();
    app.fanSpeeds.forEach((speed, index) => {
      const row = document.createElement("div");
      row.className = "fan-row";

      const label = document.createElement("label");
      label.className = "fan-label";
      label.textContent = t("fanLabel", { n: index + 1 });
      const inputId = `fanSpeed${index}`;
      label.htmlFor = inputId;

      const range = document.createElement("input");
      range.type = "range";
      range.id = inputId;
      range.min = "10";
      range.max = "100";
      range.step = "1";
      range.value = String(speed);
      range.disabled = app.busy || !isConfigured();

      const output = document.createElement("span");
      output.className = "speed-value";
      output.textContent = `${speed}%`;

      range.addEventListener("input", () => {
        const value = Number(range.value);
        app.fanSpeeds[index] = value;
        output.textContent = `${value}%`;
      });

      const apply = document.createElement("button");
      apply.type = "button";
      apply.className = "btn primary small";
      apply.textContent = t("setFan");
      apply.disabled = app.busy || !isConfigured();
      apply.addEventListener("click", () => setOneFan(index, app.fanSpeeds[index]));

      row.append(label, range, output, apply);
      container.append(row);
    });
  }

  function renderSensors() {
    const body = $("sensorBody");
    const hint = $("sensorState");
    body.replaceChildren();

    if (app.sensorState === "loading") {
      hint.textContent = t("loadingSensors");
    } else if (app.sensorState === "unconfigured") {
      hint.textContent = t("notConfiguredHint");
      hint.classList.add("notice");
    } else if (app.sensorState === "error") {
      hint.textContent = `${t("errorPrefix")}${app.sensorError}`;
    } else if (app.sensorState === "ok" && app.sensors.length === 0) {
      hint.textContent = t("emptySensors");
    } else {
      hint.textContent = "";
    }
    if (app.sensorState !== "unconfigured") {
      hint.classList.remove("notice");
    }

    for (const sensor of app.sensors) {
      const tr = document.createElement("tr");

      const name = document.createElement("td");
      name.className = "name";
      name.textContent = sensor.name;

      const reading = document.createElement("td");
      reading.className = "num";
      reading.textContent = sensor.reading;

      const unit = document.createElement("td");
      unit.textContent = sensor.unit;

      const status = document.createElement("td");
      const pill = document.createElement("span");
      const statusValue = String(sensor.status || "na");
      let statusClass = "status-pill";
      if (statusValue === "ok") {
        statusClass += " status-ok";
      } else if (statusValue === "nc") {
        statusClass += " status-warn";
      } else if (statusValue === "cr" || statusValue === "nr") {
        statusClass += " status-bad";
      }
      pill.className = statusClass;
      pill.textContent = statusValue;
      pill.title = t("statusTitle");
      status.append(pill);

      const cells = [
        name,
        reading,
        unit,
        status,
        [sensor.lower_critical, true],
        [sensor.lower_non_critical, true],
        [sensor.upper_non_critical, true],
        [sensor.upper_critical, false]
      ];
      tr.append(name, reading, unit, status);
      for (const [value, isNum] of cells.slice(4)) {
        const td = document.createElement("td");
        if (isNum) {
          td.className = "num";
        }
        td.textContent = value;
        tr.append(td);
      }
      body.append(tr);
    }
  }

  function renderAll() {
    renderStaticText();
    renderInfo();
    renderPresets();
    renderFans();
    renderSensors();
    const allRange = $("allSpeed");
    const locked = app.busy || !isConfigured();
    allRange.value = String(app.allSpeed);
    allRange.disabled = locked;
    $("setAllBtn").disabled = locked;
    $("resetAutoBtn").disabled = locked;
    $("allSpeedOut").textContent = `${app.allSpeed}%`;
  }

  async function refreshSensors(announce) {
    if (app.info && !app.info.configured) {
      app.sensorState = "unconfigured";
      app.sensorError = "";
      renderSensors();
      return;
    }
    await withBusy(async () => {
      app.sensorState = "loading";
      app.sensorError = "";
      renderSensors();
      try {
        const data = await api("/api/sensors");
        app.sensors = Array.isArray(data.sensors) ? data.sensors : [];
        app.sensorState = "ok";
        renderSensors();
        if (announce) {
          showToast(t("sensorsRefreshed"), "ok");
        }
      } catch (err) {
        app.sensorState = "error";
        app.sensorError = err && err.message ? err.message : String(err);
        renderSensors();
        showToast(t("errorPrefix") + app.sensorError, "error");
      }
    });
  }

  async function setAllFans() {
    const percent = app.allSpeed;
    await withBusy(async () => {
      const data = await api("/api/fans/all", {
        method: "POST",
        body: { percent }
      });
      showToast(t("doneSetAll", { p: data.percent }), "ok");
    });
  }

  async function setOneFan(index, percent) {
    await withBusy(async () => {
      const data = await api("/api/fans/one", {
        method: "POST",
        body: { fan: index, percent }
      });
      showToast(t("doneSetOne", { n: data.fan + 1, p: data.percent }), "ok");
    });
  }

  async function resetAuto() {
    await withBusy(async () => {
      await api("/api/fans/auto", { method: "POST" });
      showToast(t("doneReset"), "ok");
    });
  }

  async function applyPreset(preset) {
    await withBusy(async () => {
      const data = await api("/api/fans/preset", {
        method: "POST",
        body: { preset: preset.key }
      });
      showToast(t("donePreset", { name: presetName(preset) }), "ok");
      return data;
    });
  }

  function bindStaticEvents() {
    $("langToggle").addEventListener("click", async () => {
      const next = app.lang === "zh" ? "en" : "zh";
      try {
        const data = await api("/api/lang", { method: "POST", body: { lang: next } });
        app.lang = data.lang === "zh" ? "zh" : "en";
      } catch (_err) {
        app.lang = next;
      }
      hideToast();
      renderAll();
      if (app.settings && !$("settingsOverlay").hidden) {
        renderSettings(false);
      }
    });

    $("refreshBtn").addEventListener("click", () => refreshSensors(true));

    $("openIdrac").addEventListener("click", async () => {
      if (!app.info || !app.info.idrac_url) {
        return;
      }
      if (app.info.gui) {
        try {
          await api("/api/open-idrac", { method: "POST" });
        } catch (err) {
          showToast(t("errorPrefix") + (err && err.message ? err.message : String(err)), "error");
        }
      } else {
        window.open(app.info.idrac_url, "_blank", "noopener,noreferrer");
      }
    });

    $("settingsBtn").addEventListener("click", openSettings);
    $("settingsClose").addEventListener("click", closeSettings);
    $("settingsCancel").addEventListener("click", closeSettings);
    $("settingsForm").addEventListener("submit", saveSettings);
    $("settingsOverlay").addEventListener("mousedown", (event) => {
      if (event.target === $("settingsOverlay")) {
        closeSettings();
      }
    });
    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && !$("settingsOverlay").hidden) {
        closeSettings();
      }
    });

    $("allSpeed").addEventListener("input", (event) => {
      app.allSpeed = Number(event.target.value);
      $("allSpeedOut").textContent = `${app.allSpeed}%`;
    });

    $("setAllBtn").addEventListener("click", setAllFans);
    $("resetAutoBtn").addEventListener("click", resetAuto);
  }

  function hideToast() {
    window.clearTimeout(app.toastTimer);
    $("toast").className = "toast";
  }

  async function init() {
    bindStaticEvents();
    try {
      const info = await loadInfo();
      $("version").textContent = `v${info.version}`;
      if (!info.configured) {
        app.sensors = [];
        app.sensorState = "unconfigured";
        renderSensors();
        await openSettings();
        return;
      }
      await refreshSensors(false);
    } catch (err) {
      app.sensorState = "error";
      app.sensorError = err && err.message ? err.message : String(err);
      renderAll();
      showToast(t("errorPrefix") + app.sensorError, "error");
    }
  }

  document.addEventListener("DOMContentLoaded", init);
})();
