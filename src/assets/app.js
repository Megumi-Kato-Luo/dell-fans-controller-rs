(() => {
  "use strict";

  const I18N = {
    zh: {
      title: "戴尔服务器风扇控制",
      subtitle: "原生 IPMI over LAN 风扇控制",
      openIdrac: "打开 iDRAC 网页",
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
    sensors: [],
    sensorState: "idle",
    sensorError: "",
    busy: false,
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
      if (el.id === "langToggle") {
        return;
      }
      el.disabled = busy;
    });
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
      button.disabled = app.busy;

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
      range.disabled = app.busy;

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
      apply.disabled = app.busy;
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
    } else if (app.sensorState === "error") {
      hint.textContent = `${t("errorPrefix")}${app.sensorError}`;
    } else if (app.sensorState === "ok" && app.sensors.length === 0) {
      hint.textContent = t("emptySensors");
    } else {
      hint.textContent = "";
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
    renderPresets();
    renderFans();
    renderSensors();
    const allRange = $("allSpeed");
    allRange.value = String(app.allSpeed);
    allRange.disabled = app.busy;
    $("allSpeedOut").textContent = `${app.allSpeed}%`;
  }

  async function refreshSensors(announce) {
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
    $("langToggle").addEventListener("click", () => {
      app.lang = app.lang === "zh" ? "en" : "zh";
      renderAll();
      if (app.sensorState === "error" && app.sensorError) {
        $("sensorState").textContent = `${t("errorPrefix")}${app.sensorError}`;
      }
    });

    $("refreshBtn").addEventListener("click", () => refreshSensors(true));

    $("openIdrac").addEventListener("click", () => {
      if (app.info && app.info.idrac_url) {
        window.open(app.info.idrac_url, "_blank", "noopener,noreferrer");
      }
    });

    $("allSpeed").addEventListener("input", (event) => {
      app.allSpeed = Number(event.target.value);
      $("allSpeedOut").textContent = `${app.allSpeed}%`;
    });

    $("setAllBtn").addEventListener("click", setAllFans);
    $("resetAutoBtn").addEventListener("click", resetAuto);
  }

  async function init() {
    bindStaticEvents();
    try {
      const info = await api("/api/info");
      app.info = info;
      app.lang = info.lang === "zh" ? "zh" : "en";
      $("hostBadge").textContent = info.host;
      $("hostBadge").title = info.idrac_url;
      $("version").textContent = `v${info.version}`;
      renderAll();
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
