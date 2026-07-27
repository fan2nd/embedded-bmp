const tauriApi = window.__TAURI__;

const TEXT = {
  chooseImage: "\u8bf7\u9009\u62e9\u56fe\u50cf\u6587\u4ef6",
  dragReady: "\u677e\u5f00\u9f20\u6807\u5373\u53ef\u6253\u5f00\u56fe\u7247",
  dragUnsupported: "\u5f53\u524d Tauri API \u672a\u63d0\u4f9b\u62d6\u62fd\u4e8b\u4ef6",
  loadFailed: "\u52a0\u8f7d\u5931\u8d25",
  loaded: "\u5df2\u52a0\u8f7d",
  previewFailed: "\u9884\u89c8\u5931\u8d25",
  previewUpdated: "\u9884\u89c8\u5df2\u66f4\u65b0",
  editApplied: "\u753b\u7b14\u4fee\u6539\u5df2\u5e94\u7528",
  editsCleared: "\u753b\u7b14\u4fee\u6539\u5df2\u6e05\u9664",
  openFirst: "\u8bf7\u5148\u6253\u5f00\u56fe\u50cf",
  saveFailed: "\u4fdd\u5b58\u5931\u8d25",
  bmpSaved: "BMP \u5df2\u4fdd\u5b58",
  runInTauri: "\u8bf7\u5728 Tauri \u7a97\u53e3\u4e2d\u8fd0\u884c",
  output: "\u8f93\u51fa",
  bytes: "\u5b57\u8282",
  brightPixels: "\u4eae\u70b9",
  edited: "\u5df2\u7f16\u8f91",
};

const IMAGE_FILTER = {
  name: "Images",
  extensions: [
    "bmp",
    "png",
    "jpg",
    "jpeg",
    "gif",
    "tif",
    "tiff",
    "webp",
    "tga",
    "ico",
    "pnm",
    "pbm",
    "pgm",
    "ppm",
  ],
};

const el = {
  inputPath: document.querySelector("#inputPath"),
  openBtn: document.querySelector("#openBtn"),
  reloadBtn: document.querySelector("#reloadBtn"),
  outputModeInput: document.querySelector("#outputModeInput"),
  widthInput: document.querySelector("#widthInput"),
  heightInput: document.querySelector("#heightInput"),
  keepAspectInput: document.querySelector("#keepAspectInput"),
  sourceSizeBtn: document.querySelector("#sourceSizeBtn"),
  binaryControls: document.querySelector("#binaryControls"),
  thresholdInput: document.querySelector("#thresholdInput"),
  thresholdValue: document.querySelector("#thresholdValue"),
  invertInput: document.querySelector("#invertInput"),
  brushControls: document.querySelector("#brushControls"),
  brushToolInputs: document.querySelectorAll('input[name="brushTool"]'),
  rgbColorControl: document.querySelector("#rgbColorControl"),
  brushColorInput: document.querySelector("#brushColorInput"),
  grayColorControl: document.querySelector("#grayColorControl"),
  brushGrayInput: document.querySelector("#brushGrayInput"),
  brushGrayValue: document.querySelector("#brushGrayValue"),
  brushGraySwatch: document.querySelector("#brushGraySwatch"),
  binaryColorControl: document.querySelector("#binaryColorControl"),
  brushBinaryColorInputs: document.querySelectorAll('input[name="brushBinaryColor"]'),
  brushSizeInput: document.querySelector("#brushSizeInput"),
  brushSizeValue: document.querySelector("#brushSizeValue"),
  clearEditsBtn: document.querySelector("#clearEditsBtn"),
  filterInput: document.querySelector("#filterInput"),
  bmpOutputPath: document.querySelector("#bmpOutputPath"),
  chooseBmpOutputBtn: document.querySelector("#chooseBmpOutputBtn"),
  saveBmpBtn: document.querySelector("#saveBmpBtn"),
  sourceMeta: document.querySelector("#sourceMeta"),
  outputMeta: document.querySelector("#outputMeta"),
  statusText: document.querySelector("#statusText"),
  canvasWrap: document.querySelector("#canvasWrap"),
  canvas: document.querySelector("#previewCanvas"),
};

const state = {
  source: null,
  renderTimer: 0,
  lastPreviewKey: "",
  preview: null,
  binaryBitmap: null,
  edited: false,
  painting: false,
  resizeObserver: null,
  lastBrushMode: "",
};

const invoke = (...args) => tauriApi.core.invoke(...args);
const openDialog = (...args) => tauriApi.dialog.open(...args);
const saveDialog = (...args) => tauriApi.dialog.save(...args);

function normalizePath(value) {
  if (!value) {
    return "";
  }

  if (Array.isArray(value)) {
    return normalizePath(value[0]);
  }

  return String(value);
}

function setStatus(message, isError = false) {
  el.statusText.textContent = message;
  el.statusText.classList.toggle("error", isError);
}

function numberValue(input, fallback) {
  const value = Number.parseInt(input.value, 10);
  return Number.isFinite(value) && value > 0 ? Math.min(value, 8192) : fallback;
}

function currentRequest() {
  return {
    path: el.inputPath.value.trim(),
    width: numberValue(el.widthInput, state.source?.width ?? 128),
    height: numberValue(el.heightInput, state.source?.height ?? 64),
    threshold: Number.parseInt(el.thresholdInput.value, 10),
    invert: el.invertInput.checked,
    filter: el.filterInput.value,
    output_mode: el.outputModeInput.value,
  };
}

function requestKey(request) {
  return JSON.stringify(request);
}

function setDimensions(width, height) {
  el.widthInput.value = String(Math.max(1, Math.min(width, 8192)));
  el.heightInput.value = String(Math.max(1, Math.min(height, 8192)));
}

function applyAspectFromWidth() {
  if (!el.keepAspectInput.checked || !state.source) {
    return;
  }

  const width = numberValue(el.widthInput, state.source.width);
  const height = Math.max(1, Math.round((state.source.height * width) / state.source.width));
  el.heightInput.value = String(Math.min(height, 8192));
}

function applyAspectFromHeight() {
  if (!el.keepAspectInput.checked || !state.source) {
    return;
  }

  const height = numberValue(el.heightInput, state.source.height);
  const width = Math.max(1, Math.round((state.source.width * height) / state.source.height));
  el.widthInput.value = String(Math.min(width, 8192));
}

function rgbToHex(r, g, b) {
  return `#${[r, g, b]
    .map((value) => Math.max(0, Math.min(255, value)).toString(16).padStart(2, "0"))
    .join("")}`;
}

function luminanceFromRgb(r, g, b) {
  return Math.round((r * 299 + g * 587 + b * 114) / 1000);
}

function grayBrushValue() {
  const value = Number.parseInt(el.brushGrayInput.value, 10);

  return Number.isFinite(value) ? Math.max(0, Math.min(255, value)) : 255;
}

function setGrayBrushValue(value) {
  const gray = Math.max(0, Math.min(255, Number.parseInt(value, 10) || 0));
  const color = rgbToHex(gray, gray, gray);

  el.brushGrayInput.value = String(gray);
  el.brushGrayValue.textContent = String(gray);
  el.brushGraySwatch.style.backgroundColor = color;
}

function selectedBinaryBrushOn() {
  const selected = Array.from(el.brushBinaryColorInputs).find((input) => input.checked);

  return !selected || selected.value === "white";
}

function selectedBrushTool() {
  const selected = Array.from(el.brushToolInputs).find((input) => input.checked);

  return selected?.value ?? "paint";
}

function syncBrushControlsForMode() {
  const mode = el.outputModeInput.value;
  const modeChanged = state.lastBrushMode !== mode;

  if (modeChanged && mode === "gray8" && state.lastBrushMode === "rgb24") {
    const [r, g, b] = parseBrushColor();

    setGrayBrushValue(luminanceFromRgb(r, g, b));
  } else {
    setGrayBrushValue(grayBrushValue());
  }

  if (modeChanged && mode === "rgb24" && state.lastBrushMode === "gray8") {
    const gray = grayBrushValue();

    el.brushColorInput.value = rgbToHex(gray, gray, gray);
  }

  state.lastBrushMode = mode;
  el.rgbColorControl.classList.toggle("hidden", mode !== "rgb24");
  el.grayColorControl.classList.toggle("hidden", mode !== "gray8");
  el.binaryColorControl.classList.toggle("hidden", mode !== "binary1");
}

function syncModeUi() {
  const isBinary = el.outputModeInput.value === "binary1";
  const isGray = el.outputModeInput.value === "gray8";
  const isRgb = el.outputModeInput.value === "rgb24";
  const hasPreview = state.preview != null;

  syncBrushControlsForMode();
  el.binaryControls.classList.toggle("disabled", !isBinary);
  el.brushControls.classList.toggle("disabled", !hasPreview);
  el.thresholdInput.disabled = !isBinary;
  el.invertInput.disabled = !isBinary;
  el.brushToolInputs.forEach((input) => {
    input.disabled = !hasPreview;
  });
  el.brushColorInput.disabled = !hasPreview || !isRgb;
  el.brushGrayInput.disabled = !hasPreview || !isGray;
  el.brushBinaryColorInputs.forEach((input) => {
    input.disabled = !hasPreview || !isBinary;
  });
  el.brushSizeInput.disabled = !hasPreview;
  el.clearEditsBtn.disabled = !state.edited;
  el.canvas.classList.toggle("paintable", hasPreview);
}

function resetEdits() {
  state.binaryBitmap = null;
  state.edited = false;
  syncModeUi();
}

async function loadImage(path) {
  if (!path) {
    setStatus(TEXT.chooseImage, true);
    return;
  }

  try {
    const info = await invoke("load_image", { path });
    state.source = info;
    el.inputPath.value = info.path;
    setDimensions(info.width, info.height);
    el.bmpOutputPath.value = info.default_bmp_output;
    el.sourceMeta.textContent = `${info.width} x ${info.height}`;
    state.lastPreviewKey = "";
    resetEdits();
    setStatus(TEXT.loaded);
    scheduleRender();
  } catch (error) {
    setStatus(`${TEXT.loadFailed}: ${error}`, true);
  }
}

function scheduleRender() {
  window.clearTimeout(state.renderTimer);
  state.renderTimer = window.setTimeout(renderPreview, 80);
}

async function renderPreview() {
  if (!state.source) {
    return;
  }

  const request = currentRequest();
  const key = requestKey(request);

  if (key === state.lastPreviewKey) {
    return;
  }

  state.lastPreviewKey = key;
  resetEdits();

  try {
    const preview = await invoke("render_preview", { request });
    state.preview = preview;
    setBinaryBitmapFromPreview(preview);
    drawPreview(preview);
    updateOutputMeta(preview);
    setStatus(TEXT.previewUpdated);
  } catch (error) {
    state.lastPreviewKey = "";
    setStatus(`${TEXT.previewFailed}: ${error}`, true);
  }
}

function setBinaryBitmapFromPreview(preview) {
  if (preview.output_mode !== "binary1" || !preview.binary_data || preview.bytes_per_row == null) {
    state.binaryBitmap = null;
    syncModeUi();
    return;
  }

  state.binaryBitmap = {
    width: preview.width,
    height: preview.height,
    bytes_per_row: preview.bytes_per_row,
    data: Array.from(preview.binary_data),
  };
  syncModeUi();
}

function updateOutputMeta(preview = state.preview) {
  if (!preview) {
    return;
  }

  const mode = el.outputModeInput.options[el.outputModeInput.selectedIndex].textContent;
  const bright =
    preview.on_pixels == null ? "" : `, ${TEXT.brightPixels} ${preview.on_pixels}`;
  const edited = state.edited ? `, ${TEXT.edited}` : "";
  el.outputMeta.textContent = `${TEXT.output}: ${mode}, ${preview.width} x ${preview.height}, ${preview.data_len} ${TEXT.bytes}${bright}${edited}`;
}

function drawPreview(preview) {
  const ctx = el.canvas.getContext("2d", { willReadFrequently: false });
  const pixels = ctx.createImageData(preview.width, preview.height);

  el.canvas.width = preview.width;
  el.canvas.height = preview.height;
  pixels.data.set(preview.rgba);
  ctx.putImageData(pixels, 0, 0);
  fitPreviewToCanvasWrap(preview);
}

function fitPreviewToCanvasWrap(preview = state.preview) {
  if (!preview) {
    return;
  }

  const styles = window.getComputedStyle(el.canvasWrap);
  const paddingX = Number.parseFloat(styles.paddingLeft) + Number.parseFloat(styles.paddingRight);
  const paddingY = Number.parseFloat(styles.paddingTop) + Number.parseFloat(styles.paddingBottom);
  const availableWidth = Math.max(1, el.canvasWrap.clientWidth - paddingX);
  const availableHeight = Math.max(1, el.canvasWrap.clientHeight - paddingY);
  const scale = Math.max(
    0.05,
    Math.min(64, availableWidth / preview.width, availableHeight / preview.height),
  );

  el.canvas.style.width = `${Math.max(1, Math.floor(preview.width * scale))}px`;
  el.canvas.style.height = `${Math.max(1, Math.floor(preview.height * scale))}px`;
}

function getBinaryPixel(x, y) {
  const bitmap = state.binaryBitmap;
  const index = y * bitmap.bytes_per_row + Math.floor(x / 8);
  return (bitmap.data[index] & (0x80 >> (x % 8))) !== 0;
}

function setBinaryPixel(x, y, on) {
  const bitmap = state.binaryBitmap;
  const index = y * bitmap.bytes_per_row + Math.floor(x / 8);
  const mask = 0x80 >> (x % 8);

  if (on) {
    bitmap.data[index] |= mask;
  } else {
    bitmap.data[index] &= 0xff ^ mask;
  }
}

function updateBinaryPreviewPixel(x, y, on) {
  const offset = (y * state.preview.width + x) * 4;
  const value = on ? 255 : 0;

  state.preview.rgba[offset] = value;
  state.preview.rgba[offset + 1] = value;
  state.preview.rgba[offset + 2] = value;
  state.preview.rgba[offset + 3] = 255;
}

function recountBinaryPixels() {
  if (!state.binaryBitmap || !state.preview) {
    return;
  }

  let count = 0;

  for (let y = 0; y < state.binaryBitmap.height; y += 1) {
    for (let x = 0; x < state.binaryBitmap.width; x += 1) {
      if (getBinaryPixel(x, y)) {
        count += 1;
      }
    }
  }

  state.preview.on_pixels = count;
}

function redrawPreviewPixels() {
  if (!state.preview) {
    return;
  }

  const ctx = el.canvas.getContext("2d", { willReadFrequently: false });
  const pixels = ctx.createImageData(state.preview.width, state.preview.height);

  pixels.data.set(state.preview.rgba);
  ctx.putImageData(pixels, 0, 0);
}

function previewPixelOffset(x, y) {
  return (y * state.preview.width + x) * 4;
}

function previewRgbPixel(x, y) {
  const offset = previewPixelOffset(x, y);

  return [
    state.preview.rgba[offset],
    state.preview.rgba[offset + 1],
    state.preview.rgba[offset + 2],
  ];
}

function setPreviewRgbPixel(x, y, r, g, b) {
  const offset = previewPixelOffset(x, y);

  state.preview.rgba[offset] = r;
  state.preview.rgba[offset + 1] = g;
  state.preview.rgba[offset + 2] = b;
  state.preview.rgba[offset + 3] = 255;
}

function parseBrushColor() {
  const match = /^#?([0-9a-f]{6})$/i.exec(el.brushColorInput.value || "");
  const hex = match ? match[1] : "ffffff";

  return [
    Number.parseInt(hex.slice(0, 2), 16),
    Number.parseInt(hex.slice(2, 4), 16),
    Number.parseInt(hex.slice(4, 6), 16),
  ];
}

function brushPaintColor() {
  if (el.outputModeInput.value === "gray8") {
    const value = grayBrushValue();

    return [value, value, value];
  }

  const [r, g, b] = parseBrushColor();

  return [r, g, b];
}

function paintBinaryPixel(x, y, tool) {
  const before = getBinaryPixel(x, y);
  const brushOn = selectedBinaryBrushOn();
  const after = tool === "toggle" ? !before : tool === "erase" ? !brushOn : brushOn;

  if (before === after) {
    return false;
  }

  setBinaryPixel(x, y, after);
  updateBinaryPreviewPixel(x, y, after);

  return true;
}

function paintRgbPixel(x, y, tool) {
  const [beforeR, beforeG, beforeB] = previewRgbPixel(x, y);
  let after;

  if (tool === "toggle") {
    after = [255 - beforeR, 255 - beforeG, 255 - beforeB];
  } else if (tool === "erase") {
    after = [0, 0, 0];
  } else {
    after = brushPaintColor();
  }

  if (beforeR === after[0] && beforeG === after[1] && beforeB === after[2]) {
    return false;
  }

  setPreviewRgbPixel(x, y, after[0], after[1], after[2]);

  return true;
}

function canvasPixelFromEvent(event) {
  if (!state.preview) {
    return null;
  }

  const rect = el.canvas.getBoundingClientRect();
  const x = Math.floor(((event.clientX - rect.left) / rect.width) * state.preview.width);
  const y = Math.floor(((event.clientY - rect.top) / rect.height) * state.preview.height);

  if (x < 0 || y < 0 || x >= state.preview.width || y >= state.preview.height) {
    return null;
  }

  return { x, y };
}

function paintAt(point) {
  if (!state.preview) {
    return;
  }

  const isBinary = el.outputModeInput.value === "binary1";

  if (isBinary && !state.binaryBitmap) {
    return;
  }

  const size = Number.parseInt(el.brushSizeInput.value, 10);
  const radius = Math.floor(size / 2);
  const tool = selectedBrushTool();
  const width = isBinary ? state.binaryBitmap.width : state.preview.width;
  const height = isBinary ? state.binaryBitmap.height : state.preview.height;
  let changed = false;

  for (let y = point.y - radius; y <= point.y - radius + size - 1; y += 1) {
    for (let x = point.x - radius; x <= point.x - radius + size - 1; x += 1) {
      if (x < 0 || y < 0 || x >= width || y >= height) {
        continue;
      }

      changed = (isBinary ? paintBinaryPixel(x, y, tool) : paintRgbPixel(x, y, tool)) || changed;
    }
  }

  if (changed) {
    state.edited = true;

    if (isBinary) {
      recountBinaryPixels();
    }

    redrawPreviewPixels();
    updateOutputMeta();
    syncModeUi();
    setStatus(TEXT.editApplied);
  }
}

async function chooseInput() {
  const selected = await openDialog({
    multiple: false,
    directory: false,
    filters: [IMAGE_FILTER],
  });
  const path = normalizePath(selected);

  if (path) {
    await loadImage(path);
  }
}

async function chooseBmpOutput() {
  const selected = await saveDialog({
    defaultPath: el.bmpOutputPath.value || "image-converted.bmp",
    filters: [{ name: "BMP", extensions: ["bmp"] }],
  });
  const path = normalizePath(selected);

  if (path) {
    el.bmpOutputPath.value = path;
  }
}

function binaryBitmapPayload() {
  if (!state.binaryBitmap) {
    return null;
  }

  return {
    width: state.binaryBitmap.width,
    height: state.binaryBitmap.height,
    bytes_per_row: state.binaryBitmap.bytes_per_row,
    data: Array.from(state.binaryBitmap.data),
  };
}

function editedImagePayload() {
  if (!state.preview) {
    return null;
  }

  return {
    width: state.preview.width,
    height: state.preview.height,
    output_mode: el.outputModeInput.value,
    rgba: Array.from(state.preview.rgba),
  };
}

async function saveBmp() {
  if (!state.source) {
    setStatus(TEXT.openFirst, true);
    return;
  }

  if (!el.bmpOutputPath.value.trim()) {
    await chooseBmpOutput();
  }

  if (!el.bmpOutputPath.value.trim()) {
    return;
  }

  try {
    if (state.edited && el.outputModeInput.value === "binary1") {
      await invoke("save_binary_bmp", {
        request: {
          bitmap: binaryBitmapPayload(),
          output_path: el.bmpOutputPath.value.trim(),
        },
      });
    } else if (state.edited) {
      await invoke("save_edited_bmp", {
        request: {
          image: editedImagePayload(),
          output_path: el.bmpOutputPath.value.trim(),
        },
      });
    } else {
      await invoke("save_bmp", {
        request: {
          render: currentRequest(),
          output_path: el.bmpOutputPath.value.trim(),
        },
      });
    }

    setStatus(TEXT.bmpSaved);
  } catch (error) {
    setStatus(`${TEXT.saveFailed}: ${error}`, true);
  }
}

async function bindTauriDragDrop() {
  const getCurrentWebview = tauriApi.webview?.getCurrentWebview;

  if (!getCurrentWebview) {
    setStatus(TEXT.dragUnsupported, true);
    return;
  }

  const webview = getCurrentWebview();

  await webview.onDragDropEvent(async (event) => {
    if (event.payload.type === "over") {
      document.body.classList.add("drag-over");
      setStatus(TEXT.dragReady);
    } else if (event.payload.type === "drop") {
      document.body.classList.remove("drag-over");
      const path = normalizePath(event.payload.paths?.[0]);

      if (path) {
        await loadImage(path);
      }
    } else {
      document.body.classList.remove("drag-over");
    }
  });
}

function bindEvents() {
  el.openBtn.addEventListener("click", chooseInput);
  el.reloadBtn.addEventListener("click", () => loadImage(el.inputPath.value.trim()));
  el.chooseBmpOutputBtn.addEventListener("click", chooseBmpOutput);
  el.saveBmpBtn.addEventListener("click", saveBmp);
  el.clearEditsBtn.addEventListener("click", () => {
    state.lastPreviewKey = "";
    state.edited = false;
    scheduleRender();
    setStatus(TEXT.editsCleared);
  });
  el.sourceSizeBtn.addEventListener("click", () => {
    if (state.source) {
      setDimensions(state.source.width, state.source.height);
      scheduleRender();
    }
  });

  el.outputModeInput.addEventListener("change", () => {
    syncModeUi();
    scheduleRender();
  });
  el.widthInput.addEventListener("input", () => {
    applyAspectFromWidth();
    scheduleRender();
  });
  el.heightInput.addEventListener("input", () => {
    applyAspectFromHeight();
    scheduleRender();
  });
  el.thresholdInput.addEventListener("input", () => {
    el.thresholdValue.textContent = el.thresholdInput.value;
    scheduleRender();
  });
  el.invertInput.addEventListener("change", scheduleRender);
  el.filterInput.addEventListener("change", scheduleRender);
  el.brushGrayInput.addEventListener("input", () => setGrayBrushValue(el.brushGrayInput.value));
  el.brushGrayInput.addEventListener("change", () => setGrayBrushValue(el.brushGrayInput.value));
  el.brushBinaryColorInputs.forEach((input) => {
    input.addEventListener("change", syncModeUi);
  });
  el.brushSizeInput.addEventListener("input", () => {
    el.brushSizeValue.textContent = el.brushSizeInput.value;
  });
  el.canvas.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) {
      return;
    }

    const point = canvasPixelFromEvent(event);

    if (!point) {
      return;
    }

    state.painting = true;
    el.canvas.setPointerCapture(event.pointerId);
    paintAt(point);
  });
  el.canvas.addEventListener("pointermove", (event) => {
    if (!state.painting) {
      return;
    }

    const point = canvasPixelFromEvent(event);

    if (point) {
      paintAt(point);
    }
  });
  el.canvas.addEventListener("pointerup", (event) => {
    state.painting = false;

    if (el.canvas.hasPointerCapture(event.pointerId)) {
      el.canvas.releasePointerCapture(event.pointerId);
    }
  });
  el.canvas.addEventListener("pointerleave", () => {
    state.painting = false;
  });

  if ("ResizeObserver" in window) {
    state.resizeObserver = new ResizeObserver(() => fitPreviewToCanvasWrap());
    state.resizeObserver.observe(el.canvasWrap);
  } else {
    window.addEventListener("resize", () => fitPreviewToCanvasWrap());
  }
}

function boot() {
  if (!tauriApi?.core || !tauriApi?.dialog) {
    setStatus(TEXT.runInTauri, true);
    return;
  }

  syncModeUi();
  bindEvents();
  bindTauriDragDrop().catch((error) => {
    setStatus(`${TEXT.dragUnsupported}: ${error}`, true);
  });
}

boot();
