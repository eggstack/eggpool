(() => {
  "use strict";

  const namespace = window.EggPoolDashboard || (window.EggPoolDashboard = {});

  namespace.formatDurationMs = function formatDurationMs(ms) {
    if (ms === null || ms === undefined || Number.isNaN(Number(ms))) {
      return "—";
    }
    const value = Number(ms);
    if (value < 0) {
      return "—";
    }
    if (value < 1000) {
      return value.toFixed(0) + " ms";
    }
    const seconds = value / 1000;
    if (seconds < 60) {
      return seconds.toFixed(1) + " s";
    }
    const minutesTotal = Math.floor(seconds / 60);
    const secs = Math.floor(seconds - minutesTotal * 60);
    if (minutesTotal < 60) {
      return minutesTotal + "m" + secs + "s";
    }
    const hoursTotal = Math.floor(minutesTotal / 60);
    const mins = minutesTotal - hoursTotal * 60;
    if (hoursTotal < 24) {
      return hoursTotal + "h" + mins + "m";
    }
    const days = Math.floor(hoursTotal / 24);
    const hrs = hoursTotal - days * 24;
    return days + "d" + hrs + "h";
  };

  namespace.formatCount = function formatCount(n) {
    if (n === null || n === undefined || Number.isNaN(Number(n))) {
      return "—";
    }
    const value = Number(n);
    const abs = Math.abs(value);
    if (abs < 1000) {
      return value.toFixed(0);
    }
    if (abs < 1_000_000) {
      return (value / 1000).toFixed(1) + "k";
    }
    if (abs < 1_000_000_000) {
      return (value / 1_000_000).toFixed(1) + "M";
    }
    return (value / 1_000_000_000).toFixed(1) + "B";
  };

  namespace.formatTokens = function formatTokens(tokens) {
    if (
      tokens === null ||
      tokens === undefined ||
      Number.isNaN(Number(tokens))
    ) {
      return "—";
    }
    const value = Number(tokens);
    const abs = Math.abs(value);
    if (abs < 1000) {
      return value.toFixed(0);
    }
    if (abs < 1_000_000) {
      return (value / 1000).toFixed(1) + "k";
    }
    if (abs < 1_000_000_000) {
      return (value / 1_000_000).toFixed(1) + "M";
    }
    if (abs < 1_000_000_000_000) {
      return (value / 1_000_000_000).toFixed(1) + "B";
    }
    return (value / 1_000_000_000_000).toFixed(1) + "T";
  };

  namespace.formatDollarsFromMicro = function formatDollarsFromMicro(microdollars) {
    if (
      microdollars === null ||
      microdollars === undefined ||
      Number.isNaN(Number(microdollars))
    ) {
      return "—";
    }
    return "$" + (Number(microdollars) / 1_000_000).toFixed(2);
  };

  function readThemeColor(name, fallback) {
    try {
      const value = window
        .getComputedStyle(document.documentElement)
        .getPropertyValue(name)
        .trim();
      return value || fallback;
    } catch (_err) {
      return fallback;
    }
  }

  function parseCssColor(value) {
    if (typeof value !== "string") return null;
    const trimmed = value.trim().toLowerCase();
    let match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/.exec(trimmed);
    if (match) {
      const hex = match[1];
      if (hex.length === 3) {
        return {
          r: parseInt(hex[0] + hex[0], 16),
          g: parseInt(hex[1] + hex[1], 16),
          b: parseInt(hex[2] + hex[2], 16),
        };
      }
      return {
        r: parseInt(hex.slice(0, 2), 16),
        g: parseInt(hex.slice(2, 4), 16),
        b: parseInt(hex.slice(4, 6), 16),
      };
    }
    match = /^rgba?\(\s*([0-9.]+)[,\s]+([0-9.]+)[,\s]+([0-9.]+)/.exec(
      trimmed
    );
    if (match) {
      return {
        r: Number(match[1]),
        g: Number(match[2]),
        b: Number(match[3]),
      };
    }
    return null;
  }

  function relativeLuminance(color) {
    const channel = function (value) {
      const scaled = Math.max(0, Math.min(255, value)) / 255;
      return scaled <= 0.03928
        ? scaled / 12.92
        : Math.pow((scaled + 0.055) / 1.055, 2.4);
    };
    return (
      0.2126 * channel(color.r) +
      0.7152 * channel(color.g) +
      0.0722 * channel(color.b)
    );
  }

  function colorContrast(foreground, background) {
    const first = relativeLuminance(foreground);
    const second = relativeLuminance(background);
    const lighter = Math.max(first, second);
    const darker = Math.min(first, second);
    return (lighter + 0.05) / (darker + 0.05);
  }

  function formatRgb(color) {
    return (
      "rgb(" +
      Math.round(color.r) +
      ", " +
      Math.round(color.g) +
      ", " +
      Math.round(color.b) +
      ")"
    );
  }

  // Pick the minimum amount of black or white to blend into a series colour
  // so it stays distinguishable against the current theme's card surface.
  function ensureChartContrast(color, backgroundValue, minimum) {
    const foreground = parseCssColor(color);
    const background = parseCssColor(backgroundValue);
    if (!foreground || !background) return color;
    if (colorContrast(foreground, background) >= minimum) return color;
    const target =
      relativeLuminance(background) < 0.5
        ? { r: 255, g: 255, b: 255 }
        : { r: 0, g: 0, b: 0 };
    let low = 0;
    let high = 1;
    let best = foreground;
    for (let step = 0; step < 16; step++) {
      const amount = (low + high) / 2;
      const candidate = {
        r: foreground.r + (target.r - foreground.r) * amount,
        g: foreground.g + (target.g - foreground.g) * amount,
        b: foreground.b + (target.b - foreground.b) * amount,
      };
      if (colorContrast(candidate, background) >= minimum) {
        best = candidate;
        high = amount;
      } else {
        low = amount;
      }
    }
    return formatRgb(best);
  }

  function chartTheme() {
    const text = readThemeColor("--page-text", "#333333");
    const muted = readThemeColor("--text-muted", "#666666");
    const card = readThemeColor("--card-bg", "#ffffff");
    const grid = readThemeColor(
      "--table-border",
      readThemeColor(
        "--card-border",
        readThemeColor("--page-border", "rgba(128, 128, 128, 0.25)")
      )
    );
    return { text: text, muted: muted, card: card, grid: grid };
  }

  function applyChartTheme() {
    const theme = chartTheme();
    if (
      typeof window.Chart !== "undefined" &&
      window.Chart &&
      window.Chart.defaults
    ) {
      const defaults = window.Chart.defaults;
      defaults.color = theme.text;
      defaults.borderColor = theme.grid;
      if (defaults.plugins && defaults.plugins.legend) {
        if (!defaults.plugins.legend.labels) {
          defaults.plugins.legend.labels = {};
        }
        defaults.plugins.legend.labels.color = theme.text;
      }
      if (defaults.plugins && defaults.plugins.tooltip) {
        defaults.plugins.tooltip.backgroundColor = theme.card;
        defaults.plugins.tooltip.titleColor = theme.text;
        defaults.plugins.tooltip.bodyColor = theme.text;
        defaults.plugins.tooltip.borderColor = theme.grid;
        defaults.plugins.tooltip.borderWidth = 1;
      }
      if (defaults.scale) {
        if (defaults.scale.grid) defaults.scale.grid.color = theme.grid;
        if (defaults.scale.border) defaults.scale.border.color = theme.grid;
        if (defaults.scale.ticks) defaults.scale.ticks.color = theme.muted;
        if (defaults.scale.title) defaults.scale.title.color = theme.muted;
      }
    }
    return theme;
  }

  const GROUPED_TIMESERIES_PALETTE = [
    "rgb(75, 192, 192)",
    "rgb(255, 99, 132)",
    "rgb(54, 162, 235)",
    "rgb(255, 206, 86)",
    "rgb(153, 102, 255)",
    "rgb(255, 159, 64)",
    "rgb(199, 199, 199)",
    "rgb(83, 102, 89)",
    "rgb(255, 99, 71)",
    "rgb(144, 238, 144)",
    "rgb(186, 85, 211)",
    "rgb(255, 215, 0)",
  ];

  function chartSeriesColors(cardBackground) {
    return GROUPED_TIMESERIES_PALETTE.map(function (color) {
      return ensureChartContrast(color, cardBackground, 3.0);
    });
  }

  function themedScale(theme, options) {
    const scale = Object.assign({}, options || {});
    scale.ticks = Object.assign({ color: theme.muted }, scale.ticks || {});
    scale.grid = Object.assign({ color: theme.grid }, scale.grid || {});
    scale.title = Object.assign({ color: theme.muted }, scale.title || {});
    scale.border = Object.assign({ color: theme.grid }, scale.border || {});
    return scale;
  }

  function formatByteCount(bytes) {
    const numeric = Number(bytes);
    if (!Number.isFinite(numeric)) return "—";
    if (Math.abs(numeric) < 1000) return numeric.toFixed(0) + " B";
    const units = ["KB", "MB", "GB", "TB"];
    let scaled = numeric;
    let unit = "B";
    for (let index = 0; index < units.length; index++) {
      scaled /= 1000;
      unit = units[index];
      if (Math.abs(scaled) < 1000) break;
    }
    return scaled.toFixed(1) + " " + unit;
  }

  function nullableMetricValue(value) {
    if (value === null || value === undefined || value === "") return null;
    const numeric = Number(value);
    return Number.isFinite(numeric) ? numeric : null;
  }

  function metricValue(point, metric) {
    const gapWhenMissing = metric === "latency" || metric === "ttft";
    if (!point) {
      return gapWhenMissing ? null : 0;
    }
    switch (metric) {
      case "tokens":
        return Number(point.total_tokens || 0);
      case "cost":
        return Number(point.cost_microdollars || 0) / 1_000_000;
      case "errors":
        return Number(point.error_count || 0);
      case "bytes":
        return (
          Number(point.bytes_received || 0) + Number(point.bytes_emitted || 0)
        );
      case "latency":
        return nullableMetricValue(point.avg_latency_ms);
      case "ttft":
        return nullableMetricValue(point.avg_ttft_ms);
      case "requests":
      default:
        return Number(point.request_count || 0);
    }
  }

  function formatMetricTooltip(metric, label, value) {
    const numeric =
      value === null || value === undefined ? NaN : Number(value);
    if (!Number.isFinite(numeric)) return label + ": —";
    switch (metric) {
      case "cost":
        return label + ": $" + numeric.toFixed(6);
      case "tokens":
        return label + ": " + namespace.formatTokens(numeric);
      case "bytes":
        return label + ": " + formatByteCount(numeric);
      case "latency":
      case "ttft":
        return label + ": " + namespace.formatDurationMs(numeric);
      case "errors":
      case "requests":
      default:
        return label + ": " + namespace.formatCount(numeric);
    }
  }

  function formatTickValue(metric, value) {
    const numeric = Number(value);
    if (!Number.isFinite(numeric)) return "";
    if (metric === "cost") {
      const abs = Math.abs(numeric);
      if (abs === 0) return "$0";
      if (abs < 0.01) return "$" + numeric.toFixed(4);
      if (abs < 1) return "$" + numeric.toFixed(3);
      return "$" + numeric.toFixed(2);
    }
    if (metric === "latency" || metric === "ttft") {
      return namespace.formatDurationMs(numeric);
    }
    if (metric === "tokens") return namespace.formatTokens(numeric);
    if (metric === "bytes") return formatByteCount(numeric);
    return namespace.formatCount(numeric);
  }

  function destroyChartOn(canvas) {
    if (canvas && canvas.__eggpoolChart) {
      try {
        canvas.__eggpoolChart.destroy();
      } catch (_err) {
        /* ignore */
      }
      canvas.__eggpoolChart = null;
    }
  }

  function hasChartWork() {
    return Boolean(
      document.querySelector("script.static-chart-data[data-chart-id]") ||
        document.querySelector("canvas.grouped-timeseries-chart") ||
        document.getElementById("timeseries-chart") ||
        document.querySelector("[data-chart-endpoint]")
    );
  }

  // The chart runtime (Chart.js) is a separate deferred asset. dashboard.js is
  // intentionally ordered before chart.js so the data request can start while
  // chart.js downloads, and the wait below gives that deferred asset a
  // generous window to arrive on low-bandwidth SBC deployments. The wait is
  // bounded so the surface always terminates, and a wait that runs out calls
  // `onTimeout` so the page states the failure instead of leaving an
  // indefinite "Preparing chart…".
  const CHART_RUNTIME_POLL_MS = 50;
  const CHART_RUNTIME_MAX_POLLS = 200;

  function whenChartReady(callback, onTimeout) {
    if (!hasChartWork()) return;
    let attempts = 0;
    const run = function () {
      if (typeof window.Chart !== "undefined") {
        callback();
        return;
      }
      attempts += 1;
      if (attempts >= CHART_RUNTIME_MAX_POLLS) {
        console.warn("EggPoolDashboard: Chart.js not loaded");
        if (onTimeout) {
          onTimeout();
        }
        return;
      }
      window.setTimeout(run, CHART_RUNTIME_POLL_MS);
    };
    run();
  }

  // States the chart runtime never arrived. Every surface that is still
  // waiting for it says so, so the operator reads a failure rather than a
  // message that never resolves.
  function markChartRuntimeUnavailable() {
    var shells = document.querySelectorAll("[data-chart-endpoint]");
    for (var i = 0; i < shells.length; i++) {
      var shell = shells[i];
      var state = shell.getAttribute("data-chart-state");
      if (state === "loaded" || state === "empty" || state === "error") continue;
      shell.setAttribute("data-chart-state", "error");
      var textEl = shell.querySelector("span:last-child");
      if (textEl) {
        textEl.textContent = "Chart runtime unavailable — reload the page to draw it";
      }
    }
  }

  namespace.initGroupedTimeseriesCharts = function initGroupedTimeseriesCharts() {
    const canvases = document.querySelectorAll(
      "canvas.grouped-timeseries-chart"
    );
    if (canvases.length === 0) return;
    if (typeof window.Chart === "undefined") {
      console.warn("EggPoolDashboard: Chart.js not loaded");
      return;
    }
    for (let i = 0; i < canvases.length; i++) {
      const canvas = canvases[i];
      const chartId = canvas.getAttribute("data-chart-id");
      if (!chartId) continue;
      const dataScript = document.querySelector(
        'script.grouped-timeseries-data[data-chart-id="' + chartId + '"]'
      );
      if (!dataScript) continue;
      let payload;
      try {
        payload = JSON.parse(dataScript.textContent || "{}");
      } catch (err) {
        console.error(
          "EggPoolDashboard: failed to parse grouped-timeseries payload",
          err
        );
        continue;
      }
      const metric = canvas.getAttribute("data-metric") || "requests";
      const buckets = Array.isArray(payload.buckets) ? payload.buckets : [];
      const series = Array.isArray(payload.series) ? payload.series : [];
      const points = Array.isArray(payload.points) ? payload.points : [];
      const bucketTotals = Array.isArray(payload.bucket_totals)
        ? payload.bucket_totals
        : [];

      const pointIndex = new Map();
      for (let p = 0; p < points.length; p++) {
        const pt = points[p];
        const key = String(pt.series_key || "") + "::" + String(pt.bucket || "");
        pointIndex.set(key, pt);
      }

      const theme = applyChartTheme();
      const palette = chartSeriesColors(theme.card);
      const nonStackedMetric = metric === "latency" || metric === "ttft";
      const datasets = series.map((s, idx) => {
        const key = String(s.key || "");
        const data = buckets.map((b) => {
          const pt = pointIndex.get(key + "::" + String(b || ""));
          return metricValue(pt, metric);
        });
        const color = palette[idx % palette.length];
        const dataset = {
          label: String(s.label || key || "series"),
          data: data,
          backgroundColor: color,
          borderColor: color,
        };
        if (!nonStackedMetric) {
          dataset.stack = "usage";
        }
        return dataset;
      });

      destroyChartOn(canvas);
      const totalsByBucket = new Map();
      for (let t = 0; t < bucketTotals.length; t++) {
        const bt = bucketTotals[t];
        totalsByBucket.set(String(bt.bucket || ""), bt);
      }

      const yTitle = (() => {
        switch (metric) {
          case "tokens":
            return "Tokens";
          case "cost":
            return "Cost ($)";
          case "errors":
            return "Errors";
          case "bytes":
            return "Bytes";
          case "latency":
            return "Avg latency (ms)";
          case "ttft":
            return "Avg TTFT (ms)";
          case "requests":
          default:
            return "Requests";
        }
      })();

      canvas.__eggpoolChart = new window.Chart(canvas, {
        type: "bar",
        data: { labels: buckets, datasets: datasets },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          interaction: { mode: "index", intersect: false },
          plugins: {
            legend: {
              position: "bottom",
              labels: { color: theme.text },
            },
            tooltip: {
              backgroundColor: theme.card,
              titleColor: theme.text,
              bodyColor: theme.text,
              borderColor: theme.grid,
              borderWidth: 1,
              callbacks: {
                title: function (items) {
                  if (!items || !items.length) return "";
                  const idx = items[0].dataIndex;
                  return String(buckets[idx] || "");
                },
                label: function (item) {
                  const label = item.dataset.label || "";
                  const value = item.parsed ? item.parsed.y : null;
                  return formatMetricTooltip(metric, label, value);
                },
                afterBody: function (items) {
                  if (!items || !items.length) return [];
                  const idx = items[0].dataIndex;
                  const bucket = String(buckets[idx] || "");
                  const total = totalsByBucket.get(bucket) || {};
                  const lines = [
                    "",
                    "Bucket totals:",
                    "  Requests: " +
                      namespace.formatCount(total.request_count || 0),
                    "  Errors: " +
                      namespace.formatCount(total.error_count || 0),
                    "  Tokens: " +
                      namespace.formatTokens(total.total_tokens || 0),
                    "  Cost: " +
                      namespace.formatDollarsFromMicro(
                        total.cost_microdollars || 0
                      ),
                    "  Avg latency: " +
                      namespace.formatDurationMs(total.avg_latency_ms),
                    "  Avg TTFT: " +
                      namespace.formatDurationMs(total.avg_ttft_ms),
                  ];
                  return lines;
                },
              },
            },
          },
          scales: {
            x: themedScale(theme, {
              stacked: !nonStackedMetric,
              title: { display: true, text: "Time" },
            }),
            y: themedScale(theme, {
              stacked: !nonStackedMetric,
              beginAtZero: true,
              title: { display: true, text: yTitle },
              ticks: {
                callback: function (value) {
                  return formatTickValue(metric, value);
                },
              },
            }),
          },
        },
      });
    }
  };

  namespace.reinitTimeseriesChart = function reinitTimeseriesChart() {
    const canvas = document.getElementById("timeseries-chart");
    if (!canvas) return;
    if (typeof window.Chart === "undefined") return;

    destroyChartOn(canvas);

    function periodForFetch() {
      const fromCanvas =
        (canvas && canvas.getAttribute("data-period")) || "";
      const fromScript = document
        .getElementById("timeseries-initial-data")
        ?.getAttribute("data-period");
      const fromUrl =
        new URLSearchParams(window.location.search).get("period") || "";
      return fromCanvas || fromScript || fromUrl || "24h";
    }

    function renderRows(rows) {
      const list = Array.isArray(rows) ? rows : [];
      const labels = list.map(function (d) {
        return d.bucket;
      });
      const requests = list.map(function (d) {
        return Number(d.request_count || 0);
      });
      const errors = list.map(function (d) {
        return Number(d.error_count || 0);
      });
      const theme = applyChartTheme();
      const palette = chartSeriesColors(theme.card);
      destroyChartOn(canvas);
      canvas.__eggpoolChart = new window.Chart(canvas, {
        type: "line",
        data: {
          labels: labels,
          datasets: [
            {
              label: "Requests",
              data: requests,
              borderColor: palette[0],
              backgroundColor: palette[0],
              tension: 0.1,
            },
            {
              label: "Errors",
              data: errors,
              borderColor: palette[1],
              backgroundColor: palette[1],
              tension: 0.1,
            },
          ],
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          interaction: { mode: "index", intersect: false },
          plugins: {
            legend: { labels: { color: theme.text } },
            tooltip: {
              backgroundColor: theme.card,
              titleColor: theme.text,
              bodyColor: theme.text,
              borderColor: theme.grid,
              borderWidth: 1,
              callbacks: {
                label: function (item) {
                  const label = item.dataset.label || "";
                  const value = item.parsed ? item.parsed.y : null;
                  return formatMetricTooltip("requests", label, value);
                },
              },
            },
          },
          scales: {
            x: themedScale(theme, { title: { display: true, text: "Time" } }),
            y: themedScale(theme, {
              title: { display: true, text: "Count" },
              beginAtZero: true,
              ticks: {
                precision: 0,
                callback: function (value) {
                  return namespace.formatCount(value);
                },
              },
            }),
          },
        },
      });
    }

    const dataScript = document.getElementById("timeseries-initial-data");
    let inlineRows = null;
    if (dataScript && dataScript.textContent) {
      try {
        const parsed = JSON.parse(dataScript.textContent);
        if (Array.isArray(parsed)) {
          inlineRows = parsed;
        }
      } catch (err) {
        console.error(
          "EggPoolDashboard: failed to parse timeseries payload",
          err
        );
      }
    }

    if (inlineRows !== null) {
      renderRows(inlineRows);
    } else {
      const period = periodForFetch();
      fetch("/api/timeseries?period=" + encodeURIComponent(period), {
        cache: "no-store",
        headers: { "x-dashboard-refresh": "1" },
      })
        .then(function (response) {
          if (!response.ok) {
            throw new Error("timeseries fetch failed: " + response.status);
          }
          return response.json();
        })
        .then(function (data) {
          renderRows(data);
        })
        .catch(function (err) {
          console.error("Failed to load timeseries:", err);
        });
    }

    // Re-arm the in-place 60s refresh that the original inline IIFE
    // registered. Cleared and re-registered on each reinit so successive
    // auto-refresh ticks do not stack intervals on the same canvas.
    // Storing the handle at the namespace scope (not on the canvas) is
    // load-bearing: when ``#dashboard-content`` is replaced, the old
    // canvas is detached from the DOM, so a handle attached to it is
    // unreachable from the new canvas and the previous interval leaks.
    if (namespace.__timeseriesRefreshHandle) {
      window.clearInterval(namespace.__timeseriesRefreshHandle);
      namespace.__timeseriesRefreshHandle = null;
    }
    namespace.__timeseriesRefreshHandle = window.setInterval(function () {
      const period = periodForFetch();
      fetch("/api/timeseries?period=" + encodeURIComponent(period), {
        cache: "no-store",
        headers: { "x-dashboard-refresh": "1" },
      })
        .then(function (response) {
          if (!response.ok) {
            throw new Error("timeseries fetch failed: " + response.status);
          }
          return response.json();
        })
        .then(function (data) {
          if (!canvas.__eggpoolChart) return;
          const list = Array.isArray(data) ? data : [];
          const labels = list.map(function (d) {
            return d.bucket;
          });
          const requests = list.map(function (d) {
            return Number(d.request_count || 0);
          });
          const errors = list.map(function (d) {
            return Number(d.error_count || 0);
          });
          canvas.__eggpoolChart.data.labels = labels;
          canvas.__eggpoolChart.data.datasets[0].data = requests;
          canvas.__eggpoolChart.data.datasets[1].data = errors;
          canvas.__eggpoolChart.update();
        })
        .catch(function (err) {
          console.error("Failed to refresh timeseries:", err);
        });
    }, 60000);
  };

  namespace.initStaticCharts = function initStaticCharts() {
    const dataScripts = document.querySelectorAll(
      "script.static-chart-data[data-chart-id]"
    );
    if (dataScripts.length === 0) return;
    if (typeof window.Chart === "undefined") {
      console.warn("EggPoolDashboard: Chart.js not loaded");
      return;
    }
    for (let i = 0; i < dataScripts.length; i++) {
      const script = dataScripts[i];
      const chartId = script.getAttribute("data-chart-id");
      if (!chartId) continue;
      const canvas = document.getElementById(chartId);
      if (!canvas) {
        console.warn(
          "EggPoolDashboard: no canvas found for static chart",
          chartId
        );
        continue;
      }
      let payload;
      try {
        payload = JSON.parse(script.textContent || "{}");
      } catch (err) {
        console.error(
          "EggPoolDashboard: failed to parse static chart payload",
          chartId,
          err
        );
        continue;
      }
      const chartType = String(payload.type || "bar");
      const labels = Array.isArray(payload.labels) ? payload.labels : [];
      const datasets = Array.isArray(payload.datasets) ? payload.datasets : [];
      const rawOptions =
        payload.options && typeof payload.options === "object"
          ? payload.options
          : {};
      const options = Object.assign({}, rawOptions);
      if (options.animation === undefined) options.animation = false;
      if (options.normalized === undefined) options.normalized = true;
      const theme = applyChartTheme();
      const preparedDatasets = datasets.map(function (dataset) {
        const prepared = Object.assign({}, dataset);
        const adjustColor = function (value) {
          return typeof value === "string"
            ? ensureChartContrast(value, theme.card, 2.5)
            : value;
        };
        if (prepared.backgroundColor !== undefined) {
          prepared.backgroundColor = Array.isArray(prepared.backgroundColor)
            ? prepared.backgroundColor.map(adjustColor)
            : adjustColor(prepared.backgroundColor);
        }
        if (prepared.borderColor !== undefined) {
          prepared.borderColor = Array.isArray(prepared.borderColor)
            ? prepared.borderColor.map(adjustColor)
            : adjustColor(prepared.borderColor);
        }
        return prepared;
      });
      const rawPlugins =
        options.plugins && typeof options.plugins === "object"
          ? options.plugins
          : {};
      const plugins = Object.assign({}, rawPlugins);
      const legend =
        plugins.legend && typeof plugins.legend === "object"
          ? Object.assign({}, plugins.legend)
          : {};
      legend.labels = Object.assign(
        { color: theme.text },
        legend.labels && typeof legend.labels === "object"
          ? legend.labels
          : {}
      );
      plugins.legend = legend;
      const tooltip =
        plugins.tooltip && typeof plugins.tooltip === "object"
          ? Object.assign({}, plugins.tooltip)
          : {};
      tooltip.backgroundColor = tooltip.backgroundColor || theme.card;
      tooltip.titleColor = tooltip.titleColor || theme.text;
      tooltip.bodyColor = tooltip.bodyColor || theme.text;
      tooltip.borderColor = tooltip.borderColor || theme.grid;
      if (tooltip.borderWidth === undefined) tooltip.borderWidth = 1;
      tooltip.callbacks = Object.assign(
        {
          label: function (item) {
            const label = item.dataset.label || "";
            const value = item.parsed ? item.parsed.y : null;
            return formatMetricTooltip("requests", label, value);
          },
        },
        tooltip.callbacks && typeof tooltip.callbacks === "object"
          ? tooltip.callbacks
          : {}
      );
      plugins.tooltip = tooltip;
      options.plugins = plugins;
      const rawScales =
        options.scales && typeof options.scales === "object"
          ? options.scales
          : {};
      const scales = {};
      Object.keys(rawScales).forEach(function (key) {
        scales[key] = themedScale(theme, rawScales[key]);
      });
      options.scales = scales;
      destroyChartOn(canvas);
      canvas.__eggpoolChart = new window.Chart(canvas, {
        type: chartType,
        data: { labels: labels, datasets: preparedDatasets },
        options: options,
      });
    }
  };

  namespace.initChartLoadingShells = function initChartLoadingShells() {
    var shells = document.querySelectorAll("[data-chart-endpoint]");
    if (shells.length === 0) return;
    if (!namespace.__chartHydrationInflight) {
      namespace.__chartHydrationInflight = {};
    }
    if (!namespace.__chartHydrationHandles) {
      namespace.__chartHydrationHandles = {};
    }
    if (!namespace.__chartHydrationData) {
      namespace.__chartHydrationData = {};
    }
    if (!namespace.__chartRuntimeWaits) {
      namespace.__chartRuntimeWaits = {};
    }

    function showState(shell, state, message) {
      shell.setAttribute("data-chart-state", state);
      var textEl = shell.querySelector("span:last-child");
      if (textEl && message) textEl.textContent = message;
    }

    // Waits for the chart runtime to arrive and then draws the payload that
    // was already fetched. The payload is never fetched again: the wait only
    // draws what is in hand. The wait is bounded, and a wait that runs out
    // states the failure rather than leaving an indefinite "Preparing chart…".
    // The handle is cleared as soon as it resolves, fails, or is superseded,
    // so no timer outlives the canvas it updates.
    function waitForChartRuntime(shell, canvasId, data) {
      if (namespace.__chartRuntimeWaits[canvasId]) {
        return;
      }
      var polls = 0;
      var handle = window.setInterval(function () {
        if (typeof window.Chart !== "undefined") {
          window.clearInterval(handle);
          namespace.__chartRuntimeWaits[canvasId] = null;
          renderIntoShell(shell, canvasId, data);
          return;
        }
        polls += 1;
        if (polls >= CHART_RUNTIME_MAX_POLLS) {
          window.clearInterval(handle);
          namespace.__chartRuntimeWaits[canvasId] = null;
          showState(
            shell,
            "error",
            "Chart runtime unavailable — reload the page to draw it"
          );
        }
      }, CHART_RUNTIME_POLL_MS);
      namespace.__chartRuntimeWaits[canvasId] = handle;
    }

    function renderIntoShell(shell, canvasId, data) {
      // Auto-refresh replaces the shell's parent with new HTML. A response
      // from the old shell must never insert a second canvas into the new DOM.
      if (shell.getAttribute("data-chart-state") === "loaded") return;
      var list = Array.isArray(data) ? data : [];
      if (list.length === 0) {
        showState(shell, "empty", "No data for selected period");
        return;
      }

      // Start the data request independently of Chart.js. The latter is the
      // largest dashboard asset, and waiting for it here makes the chart API
      // request pay the full script-load latency before it even starts. The
      // payload is kept, and drawn as soon as the runtime arrives.
      if (typeof window.Chart === "undefined") {
        namespace.__chartHydrationData[canvasId] = data;
        showState(shell, "ready", "Preparing chart…");
        waitForChartRuntime(shell, canvasId, data);
        return;
      }

      showState(shell, "loaded", "");
      shell.style.display = "none";
      var panel = shell.closest(".panel") || shell.parentElement;
      if (!panel) return;
      var wrap = document.createElement("div");
      wrap.className = "chart-wrap";
      wrap.style.height = shell.style.height || "300px";
      var canvas = document.createElement("canvas");
      canvas.id = canvasId;
      // The canvas carries no text of its own, so it needs an accessible name
      // that says what it plots.
      canvas.setAttribute("role", "img");
      canvas.setAttribute(
        "aria-label",
        "Requests and errors over the selected period"
      );
      var periodFromShell = "";
      var ds = shell.getAttribute("data-chart-endpoint") || "";
      var pm = ds.match(/period=([^&]+)/);
      if (pm) periodFromShell = decodeURIComponent(pm[1]);
      canvas.setAttribute("data-period", periodFromShell);
      wrap.appendChild(canvas);
      panel.insertBefore(wrap, shell);
      var period = periodFromShell || "24h";
      var labels = list.map(function (d) { return d.bucket; });
      var requests = list.map(function (d) { return Number(d.request_count || 0); });
      var errors = list.map(function (d) { return Number(d.error_count || 0); });
      var theme = applyChartTheme();
      var palette = chartSeriesColors(theme.card);
      canvas.__eggpoolChart = new window.Chart(canvas, {
        type: "line",
        data: {
          labels: labels,
          datasets: [
            {
              label: "Requests",
              data: requests,
              borderColor: palette[0],
              backgroundColor: palette[0],
              tension: 0.1,
            },
            {
              label: "Errors",
              data: errors,
              borderColor: palette[1],
              backgroundColor: palette[1],
              tension: 0.1,
            },
          ],
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          animation: false,
          normalized: true,
          interaction: { mode: "index", intersect: false },
          plugins: {
            legend: { labels: { color: theme.text } },
            tooltip: {
              backgroundColor: theme.card,
              titleColor: theme.text,
              bodyColor: theme.text,
              borderColor: theme.grid,
              borderWidth: 1,
              callbacks: {
                label: function (item) {
                  var label = item.dataset.label || "";
                  var value = item.parsed ? item.parsed.y : null;
                  return formatMetricTooltip("requests", label, value);
                },
              },
            },
          },
          scales: {
            x: themedScale(theme, { title: { display: true, text: "Time" } }),
            y: themedScale(theme, {
              title: { display: true, text: "Count" },
              beginAtZero: true,
              ticks: {
                precision: 0,
                callback: function (value) {
                  return namespace.formatCount(value);
                },
              },
            }),
          },
        },
      });
      if (namespace.__chartHydrationHandles[canvasId]) {
        window.clearInterval(namespace.__chartHydrationHandles[canvasId]);
      }
      namespace.__chartHydrationHandles[canvasId] = window.setInterval(function () {
        var p = period;
        // The auto-refresh tick replaces the page content. A canvas that is
        // no longer in the document has nothing left to update, and the timer
        // that outlived it would keep it alive.
        if (!canvas.isConnected) {
          window.clearInterval(namespace.__chartHydrationHandles[canvasId]);
          namespace.__chartHydrationHandles[canvasId] = null;
          return;
        }
        fetch("/api/timeseries?period=" + encodeURIComponent(p), {
          cache: "no-store",
          headers: { "x-dashboard-refresh": "1" },
        })
          .then(function (r) { if (!r.ok) throw new Error("refresh failed"); return r.json(); })
          .then(function (d) {
            if (!canvas.__eggpoolChart) return;
            var rows = Array.isArray(d) ? d : [];
            canvas.__eggpoolChart.data.labels = rows.map(function (r) { return r.bucket; });
            canvas.__eggpoolChart.data.datasets[0].data = rows.map(function (r) { return Number(r.request_count || 0); });
            canvas.__eggpoolChart.data.datasets[1].data = rows.map(function (r) { return Number(r.error_count || 0); });
            canvas.__eggpoolChart.update("none");
          })
          .catch(function () {});
      }, 60000);
    }

    for (var i = 0; i < shells.length; i++) {
      (function (shell) {
        var canvasId = shell.getAttribute("data-chart-canvas") || "";
        var endpoint = shell.getAttribute("data-chart-endpoint") || "";
        if (!endpoint || !canvasId) return;
        var currentState = shell.getAttribute("data-chart-state");
        if (currentState === "loaded" || currentState === "empty" || currentState === "error") return;
        if (namespace.__chartHydrationHandles[canvasId]) {
          window.clearInterval(namespace.__chartHydrationHandles[canvasId]);
          namespace.__chartHydrationHandles[canvasId] = null;
        }
        if (namespace.__chartRuntimeWaits[canvasId]) {
          window.clearInterval(namespace.__chartRuntimeWaits[canvasId]);
          namespace.__chartRuntimeWaits[canvasId] = null;
        }
        showState(shell, "loading", "Loading chart data\u2026");
        var decoded = endpoint.replace(/&amp;/g, "&");
        if (Object.prototype.hasOwnProperty.call(namespace.__chartHydrationData, canvasId)) {
          var readyData = namespace.__chartHydrationData[canvasId];
          delete namespace.__chartHydrationData[canvasId];
          renderIntoShell(shell, canvasId, readyData);
          return;
        }
        if (namespace.__chartHydrationInflight[decoded]) {
          namespace.__chartHydrationInflight[decoded].then(
            function (data) { renderIntoShell(shell, canvasId, data); },
            function () { showState(shell, "error", "Chart data unavailable"); }
          );
          return;
        }
        var promise = fetch(decoded, { cache: "no-store", headers: { "x-dashboard-refresh": "1" } })
          .then(function (response) {
            if (!response.ok) throw new Error("chart fetch failed: " + response.status);
            return response.json();
          });
        namespace.__chartHydrationInflight[decoded] = promise;
        promise.then(
          function (data) { renderIntoShell(shell, canvasId, data); },
          function () { showState(shell, "error", "Chart data unavailable"); }
        ).then(
          function () { delete namespace.__chartHydrationInflight[decoded]; },
          function () { delete namespace.__chartHydrationInflight[decoded]; }
        );
      })(shells[i]);
    }
  };

  namespace.bootstrap = function bootstrap() {
    // Park the 180-day heatmaps on the newest week before anything can
    // measure or hover them. The scroller starts at `scrollLeft: 0`, which is
    // the *oldest* week (the leftmost tooltip is the start of the window, the
    // rightmost is today), so on a phone — where the grid is 499px of content
    // in a 309px box and only ~62% is visible — the panel opened on data six
    // months stale with the current week off-screen and no scroll affordance on
    // touch. Gated on `scrollLeft === 0` so it never fights an operator who has
    // deliberately scrolled back, and so an auto-refresh tick that swaps in a
    // fresh node re-lands on the newest week without yanking a scrolled view.
    try {
      var heatmaps = document.querySelectorAll(".heatmap");
      for (var h = 0; h < heatmaps.length; h++) {
        if (heatmaps[h].scrollLeft === 0) {
          heatmaps[h].scrollLeft = heatmaps[h].scrollWidth;
        }
      }
    } catch (err) {
      console.error("EggPoolDashboard: heatmap scroll failed", err);
    }
    // Hydrate API-backed chart shells immediately. Chart.js is independent
    // work, so its download must not delay the data request.
    try {
      namespace.initChartLoadingShells();
    } catch (err) {
      console.error("EggPoolDashboard: initial chart hydration failed", err);
    }
    whenChartReady(function () {
      try {
        namespace.initStaticCharts();
      } catch (err) {
        console.error(
          "EggPoolDashboard: initStaticCharts failed",
          err
        );
      }
      try {
        namespace.initGroupedTimeseriesCharts();
      } catch (err) {
        console.error(
          "EggPoolDashboard: initGroupedTimeseriesCharts failed",
          err
        );
      }
      try {
        if (document.getElementById("timeseries-chart")) {
          namespace.reinitTimeseriesChart();
        }
      } catch (err) {
        console.error("EggPoolDashboard: reinitTimeseriesChart failed", err);
      }
      try {
        namespace.initChartLoadingShells();
      } catch (err) {
        console.error("EggPoolDashboard: initChartLoadingShells failed", err);
      }
    }, markChartRuntimeUnavailable);
    try {
      namespace.initTimeseriesControls();
    } catch (err) {
      console.error(
        "EggPoolDashboard: initTimeseriesControls failed",
        err
      );
    }
    try {
      namespace.initNavToggle();
    } catch (err) {
      console.error("EggPoolDashboard: initNavToggle failed", err);
    }
    try {
      namespace.initNumberSteppers();
    } catch (err) {
      console.error("EggPoolDashboard: initNumberSteppers failed", err);
    }
  }

  function fetchGroupedTimeseries(params) {
    const search = new URLSearchParams();
    for (const key in params) {
      if (!Object.prototype.hasOwnProperty.call(params, key)) continue;
      const value = params[key];
      if (value === null || value === undefined || value === "") continue;
      search.set(key, String(value));
    }
    const url = "/api/timeseries/grouped" + (search.toString() ? "?" + search.toString() : "");
    return fetch(url, {
      cache: "no-store",
      headers: { "x-dashboard-refresh": "1" },
    })
      .then(function (response) {
        if (!response.ok) {
          throw new Error(
            "grouped timeseries fetch failed: " + response.status
          );
        }
        return response.json();
      });
  }

  function readTimeseriesParams(form) {
    const data = new FormData(form);
    const get = function (name) {
      const value = data.get(name);
      return value === null ? "" : String(value);
    };
    const periodSelect = document.querySelector(
      'form[data-period-selector] select[name="period"]'
    );
    const period =
      (periodSelect && periodSelect.value) ||
      get("period") ||
      new URLSearchParams(window.location.search).get("period") ||
      "24h";
    const bucketRaw = get("bucket") || "auto";
    // "auto" is the period-aware default; let the server resolve it so
    // the URL stays clean and operators don't have to flip buckets when
    // they switch periods.
    return {
      period: period,
      bucket: bucketRaw === "auto" ? "" : bucketRaw,
      group_by: get("group_by") || "provider_model",
      metric: get("metric") || "tokens",
      limit: get("limit") || "12",
      account: get("account") || "",
      model: get("model") || "",
    };
  }

  function syncTimeseriesPeriod(form) {
    if (!form) return;
    const periodSelect = document.querySelector(
      'form[data-period-selector] select[name="period"]'
    );
    if (!periodSelect) return;
    const periodInput = form.querySelector('input[name="period"]');
    if (periodInput) {
      periodInput.value = periodSelect.value;
    }
  }

  function setChartData(chartId, payload) {
    const script = document.querySelector(
      'script.grouped-timeseries-data[data-chart-id="' + chartId + '"]'
    );
    if (script) {
      script.textContent = JSON.stringify(payload);
    }
    const panel = script ? script.closest(".timeseries-chart-panel") : null;
    const container = panel ? panel.querySelector(".chart-container") : null;
    const empty = panel ? panel.querySelector(".grouped-timeseries-empty") : null;
    const points = payload && Array.isArray(payload.points) ? payload.points : [];
    const buckets = payload && Array.isArray(payload.buckets) ? payload.buckets : [];
    const hasData = points.length > 0 && buckets.length > 0;
    if (container) {
      container.style.display = hasData ? "" : "none";
    }
    const canvas = panel
      ? panel.querySelector("canvas.grouped-timeseries-chart")
      : null;
    if (canvas) {
      canvas.style.display = hasData ? "" : "none";
    }
    if (empty) {
      empty.style.display = hasData ? "none" : "";
    }
  }

  namespace.refreshGroupedTimeseriesChart = function refreshGroupedTimeseriesChart(
    form
  ) {
    syncTimeseriesPeriod(form);
    const params = readTimeseriesParams(form);
    const canvas = document.querySelector(
      'canvas.grouped-timeseries-chart[data-chart-id="grouped-timeseries-chart"]'
    );
    if (!canvas) return Promise.resolve();
    const chartId = canvas.getAttribute("data-chart-id");
    if (form.dataset && form.dataset.timeseriesBusy === "1") {
      return Promise.resolve();
    }
    if (form.dataset) form.dataset.timeseriesBusy = "1";
    return fetchGroupedTimeseries(params)
      .then(function (payload) {
        setChartData(chartId, payload || {});
        if (typeof namespace.initGroupedTimeseriesCharts === "function") {
          namespace.initGroupedTimeseriesCharts();
        }
      })
      .catch(function (err) {
        console.error("Failed to refresh grouped timeseries chart:", err);
      })
      .then(function () {
        if (form.dataset) form.dataset.timeseriesBusy = "0";
      });
  };

  namespace.initTimeseriesControls = function initTimeseriesControls() {
    const forms = document.querySelectorAll("form[data-timeseries-controls]");
    for (let i = 0; i < forms.length; i++) {
      const form = forms[i];
      if (form.__eggpoolTimeseriesWired) continue;
      form.__eggpoolTimeseriesWired = true;
      // The server now reads bucket/group_by/metric/limit/account/model, and
      // this page's two tables plus the heading are all rendered from the
      // resulting projection. Refreshing only the chart on `change` (the
      // previous behaviour) left the chart showing the new grouping while
      // both tables kept the old rows and the URL carried no filters. Submit
      // natively so the chart, the tables, the heading, and the URL are all
      // driven by the same query.
      const accountInput = form.querySelector(
        'input[name="account"], select[name="account"]'
      );
      const modelInput = form.querySelector(
        'input[name="model"], select[name="model"]'
      );
      const textFilter = function (input) {
        if (!input || input.tagName !== "INPUT") return;
        let lastValue = input.value;
        input.addEventListener("input", function () {
          const value = input.value;
          if (value === lastValue) return;
          lastValue = value;
          form.submit();
        });
      };
      textFilter(accountInput);
      textFilter(modelInput);
    }

    const periodForms = document.querySelectorAll(
      "form[data-period-selector]"
    );
    const timeseriesForm = document.querySelector(
      "form[data-timeseries-controls]"
    );
    for (let p = 0; p < periodForms.length; p++) {
      const periodForm = periodForms[p];
      if (periodForm.__eggpoolPeriodWired) continue;
      periodForm.__eggpoolPeriodWired = true;
      // The timeseries page renders three period-dependent surfaces
      // (grouped chart, grouped detail table, aggregate per-bucket
      // table) plus the page heading/footer period label. The dedi-
      // cated timeseries filter form's AJAX path only refreshes the
      // grouped chart, so on this page the top period selector must
      // submit the form to keep every surface and the URL in sync.
      // Sibling auxiliary GET forms that just toggle ``data-auto-submit``
      // filters continue to use the AJAX refresh when a timeseries
      // filter form is present (e.g. Bandwidth page) and submit the
      // page otherwise (e.g. Accounts page).
      const onTimeseriesPage = periodForm.classList.contains(
        "timeseries-period-selector"
      );
      const select = periodForm.querySelector('select[name="period"]');
      if (select) {
        select.addEventListener("change", function () {
          if (onTimeseriesPage) {
            periodForm.submit();
          } else if (
            timeseriesForm
            && typeof namespace.refreshGroupedTimeseriesChart === "function"
          ) {
            syncTimeseriesPeriod(timeseriesForm);
            namespace.refreshGroupedTimeseriesChart(timeseriesForm);
          } else {
            periodForm.submit();
          }
        });
      }
      // Auto-submit any other `data-auto-submit` selects inside the
      // same form (e.g. the "Show disabled accounts" toggle on the
      // Accounts page).  Wire independently of whether the period
      // select exists so a filter-only GET form also gets the
      // auto-submit treatment without depending on the period select.
      const autoSubmits = periodForm.querySelectorAll(
        "select[data-auto-submit]"
      );
      for (let s = 0; s < autoSubmits.length; s++) {
        const autoSelect = autoSubmits[s];
        if (autoSelect === select) continue;
        autoSelect.addEventListener("change", function () {
          if (onTimeseriesPage) {
            periodForm.submit();
          } else if (
            timeseriesForm
            && typeof namespace.refreshGroupedTimeseriesChart === "function"
          ) {
            namespace.refreshGroupedTimeseriesChart(timeseriesForm);
          } else {
            periodForm.submit();
          }
        });
      }
    }

    // Filter forms that carry a `data-auto-submit` select but no period
    // selector (Events "Type", Bandwidth "Account") are plain GET forms whose
    // only submit control lives inside <noscript>. The loop above never saw
    // them, so with scripting enabled changing the select did nothing at all.
    // Submit the owning form natively on change; these forms already carry
    // hidden `period` and `theme` inputs, so the navigation preserves
    // context. Forms that do have a period selector are skipped here and keep
    // the richer behaviour handled above.
    const standaloneAutoSubmits = document.querySelectorAll(
      "form select[data-auto-submit]"
    );
    for (let a = 0; a < standaloneAutoSubmits.length; a++) {
      const autoSelect = standaloneAutoSubmits[a];
      const owningForm = autoSelect.form;
      if (!owningForm || owningForm.hasAttribute("data-period-selector")) {
        continue;
      }
      if (autoSelect.__eggpoolStandaloneAutoSubmitWired) continue;
      autoSelect.__eggpoolStandaloneAutoSubmitWired = true;
      autoSelect.addEventListener("change", function () {
        autoSelect.form.submit();
      });
    }
  };

  // Wire the themed -/+ boxes around `.number-stepper` inputs so they
  // increment / decrement the value within the input's [min,max]
  // bounds.  Falls through silently when the surrounding input is
  // missing ``min``/``max`` (treated as unbounded); clamps otherwise.
  // Re-init is idempotent via the `__eggpoolStepperWired` flag, matching
  // the pattern used by the timeseries
  // controls so the auto-refresh loop does not stack handlers.
  namespace.initNumberSteppers = function initNumberSteppers() {
    const steppers = document.querySelectorAll(".number-stepper");
    for (let i = 0; i < steppers.length; i++) {
      const stepper = steppers[i];
      if (stepper.__eggpoolStepperWired) continue;
      stepper.__eggpoolStepperWired = true;
      const input = stepper.querySelector(
        'input[data-stepper-input], input[type="number"]'
      );
      if (!input) continue;
      const minAttr = input.getAttribute("min");
      const maxAttr = input.getAttribute("max");
      const min = minAttr !== null && minAttr !== "" ? Number(minAttr) : null;
      const max = maxAttr !== null && maxAttr !== "" ? Number(maxAttr) : null;
      const stepAttr = input.getAttribute("step");
      const step =
        stepAttr !== null && stepAttr !== "" && Number(stepAttr) > 0
          ? Number(stepAttr)
          : 1;
      const buttons = stepper.querySelectorAll(
        "button[data-stepper-action]"
      );
      const adjust = function (delta) {
        const current = Number(input.value);
        const base = Number.isFinite(current) ? current : (min !== null ? min : 0);
        let next = base + delta;
        if (min !== null && Number.isFinite(min) && next < min) next = min;
        if (max !== null && Number.isFinite(max) && next > max) next = max;
        input.value = String(next);
        input.dispatchEvent(new Event("change", { bubbles: true }));
      };
      for (let b = 0; b < buttons.length; b++) {
        const btn = buttons[b];
        btn.addEventListener("click", function (event) {
          event.preventDefault();
          const action = btn.getAttribute("data-stepper-action");
          adjust(action === "inc" ? step : -step);
          input.focus();
        });
      }
    }
  };

  // Wire the mobile burger button that toggles the page-link menu
  // dropdown.  On viewports ≥761px the burger is hidden via CSS and
  // the menu is always rendered inline, so the JS is a no-op there.
  // On narrower viewports the burger is visible and the menu only
  // shows when `.topnav-open` is set on the sibling `nav.topnav`
  // (the burger itself is a direct child of `header.topbar`, not a
  // descendant of `nav.topnav`, so the topbar lays burger / h1 /
  // nav out inline on a single row on mobile).
  //
  // Dismissal rules:
  // - click the burger again to close
  // - press Escape inside the nav to close and return focus to the
  //   burger
  // - click any menu link to close (lets navigation proceed)
  // - click anywhere outside both the nav and the burger to close
  //
  // Re-init is idempotent via the `__eggpoolNavWired` flag, matching
  // the pattern used by the timeseries
  // controls so the auto-refresh loop does not stack handlers.
  namespace.initNavToggle = function initNavToggle() {
    const burger = document.querySelector("header.topbar .topnav-burger");
    const menu = document.querySelector("header.topbar .topnav-menu");
    if (!burger || !menu) return;
    const nav = document.querySelector("header.topbar nav.topnav");
    if (!nav) return;
    if (burger.__eggpoolNavWired) return;
    burger.__eggpoolNavWired = true;

    // The burger no longer renders a `data-tooltip` attribute (the
    // hamburger glyph is self-explanatory on a phone) so we only
    // have to swap the `aria-label` between the open and close copy
    // for assistive tech.  Capture the original label once so we can
    // restore it on close without re-reading it from the DOM.
    const originalAriaLabel = burger.getAttribute("aria-label") || "";

    const setOpen = function (open) {
      if (open) {
        nav.classList.add("topnav-open");
        burger.setAttribute("aria-expanded", "true");
        burger.setAttribute("aria-label", "Close page menu");
      } else {
        nav.classList.remove("topnav-open");
        burger.setAttribute("aria-expanded", "false");
        burger.setAttribute("aria-label", originalAriaLabel);
      }
    };

    burger.addEventListener("click", function (event) {
      event.preventDefault();
      const expanded = burger.getAttribute("aria-expanded") === "true";
      setOpen(!expanded);
    });

    nav.addEventListener("keydown", function (event) {
      if (event.key === "Escape" || event.key === "Esc") {
        const wasOpen = burger.getAttribute("aria-expanded") === "true";
        if (!wasOpen) return;
        event.preventDefault();
        setOpen(false);
        try {
          burger.focus();
        } catch (_err) {
          /* ignore */
        }
      }
    });

    // Escape also has to work when focus is on `<body>`. Safari does not focus
    // a `<button>` on click, so opening the menu from the burger leaves focus
    // on the body and the `nav` listener above never fires — the one dismissal
    // route a phone user is most likely to try did nothing. The burger is a
    // *sibling* of `nav.topnav`, not a descendant, so this cannot be handled by
    // moving the existing listener onto the topbar without also catching
    // unrelated keys. Gated on `aria-expanded` so it is inert while closed.
    document.addEventListener("keydown", function (event) {
      if (event.key !== "Escape" && event.key !== "Esc") return;
      if (burger.getAttribute("aria-expanded") !== "true") return;
      event.preventDefault();
      setOpen(false);
      try {
        burger.focus();
      } catch (_err) {
        /* ignore */
      }
    });

    // Collapse the dropdown when the viewport leaves the burger range.
    // `.topnav-open` is only ever removed by a user event, so rotating a
    // tablet or dragging a desktop window down past 761px left the menu
    // stuck open: measured at 320px -> 900px -> 320px the panel came back at
    // 320x648 with `aria-expanded="true"` and the burger still drawing the X
    // glyph, with no user action to explain it. The wide layout shows the menu
    // unconditionally, so the class is harmless while it is offscreen — but it
    // has to be cleared before the viewport comes back down.
    if (window.matchMedia) {
      const wide = window.matchMedia("(min-width: 761px)");
      const onBreakpointChange = function (event) {
        if (event.matches) {
          setOpen(false);
        }
      };
      if (typeof wide.addEventListener === "function") {
        wide.addEventListener("change", onBreakpointChange);
      } else if (typeof wide.addListener === "function") {
        // Safari < 14 and other pre-`change`-listeners UAs.
        wide.addListener(onBreakpointChange);
      }
    }

    const links = menu.querySelectorAll("a");
    for (let i = 0; i < links.length; i++) {
      links[i].addEventListener("click", function () {
        setOpen(false);
      });
    }

    document.addEventListener("click", function (event) {
      const target = event.target;
      if (!(target instanceof Node)) return;
      // The burger button is a sibling of `<nav>`, not a descendant,
      // so it is NOT covered by `nav.contains(target)`.  Check it
      // explicitly — otherwise clicking the burger to open the menu
      // would immediately re-close it via this outside-click handler.
      if (nav.contains(target) || burger.contains(target)) return;
      setOpen(false);
    });
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", namespace.bootstrap);
  } else {
    namespace.bootstrap();
  }
})();
