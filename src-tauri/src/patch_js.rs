//! 页面初始化时注入的 JavaScript 补丁。
//!
//! 注意：这里的 JS 与 Rust 侧导航拦截是两道独立的防线，缺一不可。

/// 注入到页面的初始化脚本。
///
/// # 闪退根因与修复
///
/// 现象：打开 muse.ai 后点击左侧栏「动态 / 点子 / 目标」等切换视图的图标，
/// 整个客户端立即闪退。
///
/// 根因（用 gdb 抓主进程 + apport core dump 分析 WebKitWebProcess 确认）：
/// muse.ai 是 React SPA，侧边栏切换用 View Transitions API
/// (`document.startViewTransition`) 做动画。系统 WebKitGTK 2.50.4 对该 API
/// 的实现有空指针 bug：JSCore 调用 WebKit 内部函数时 `rdi=NULL`，
/// 在 `mov 0x48(%rdi)` 处 SIGSEGV，导致整个 WebView 进程崩溃。
/// 与新建窗口 / `window.open` 无关（调试期已逐一排除）。
///
/// 修复：把 `document.startViewTransition` 降级为直接执行回调的兼容实现，
/// 保留 thenable 返回值避免调用方报错，绕开 WebKit 有 bug 的原生实现。
/// 动画退化为瞬时切换，功能不受影响。
///
/// 另外覆盖 `window.open` / 用捕获阶段监听拦截 `target=_blank` 点击，
/// 避免新建 WebView，防御 WebKitGTK 其它相关崩溃。
///
/// # 页面卡死（无法点击/打字）根因与修复
///
/// 现场排查：卡死时 WebProcess 里有 21 个 GStreamer 媒体线程
/// (`qtdemux` / `typefind` / `vqueue` / `multiqueue` / `webkitwebsrc`)
/// 全部卡在 `futex_wait_queue`，主线程被拖住，X11 外壳还能响应但页面无响应。
/// muse.ai 的「动态 / 点子」时间线会并发预加载多个 MP4 预览，
/// WebKitGTK 2.50.4 的 GStreamer 后端在多路视频下死锁。
///
/// 修复思路：不全局封死视频（那会砍掉用户主动点播），而是限制并发——
/// 只让进入视口的视频加载，同一时刻最多 1 路活跃，离开视口就释放管道。
/// MutationObserver 只监听 childList（不监听 attributes），
/// 因此修改 src/preload 不会形成反馈循环。
pub const PATCH_JS: &str = r#"
(function () {
  // 1) 禁用 View Transitions API（WebKitGTK 2.50.4 有空指针崩溃 bug）。
  if (document.startViewTransition) {
    document.startViewTransition = function (cb) {
      try { if (typeof cb === 'function') { cb(); } } catch (e) {}
      return {
        finished: Promise.resolve(),
        ready: Promise.resolve(),
        updateCallbackDone: Promise.resolve(),
        skipTransition: function () {}
      };
    };
  }

  // 2) 覆盖 window.open：内部域名改成当前窗口导航。
  //    外部脚本 URL（如 Stripe 的 controller iframe）静默忽略——
  //    否则会被 on_navigation 当成外链交给 xdg-open，弹出浏览器窗口。
  window.open = function (url) {
    if (url) {
      try {
        var u = new URL(String(url), location.href);
        var h = (u.hostname || '').toLowerCase();
        if (/^(.+\.)?(muse\.ai|meta\.com|facebook\.com|metaaiusercontent\.com)$/.test(h)) {
          window.location.href = u.href;
        }
      } catch (e) {}
    }
    return null;
  };

  // 3) 拦截 target=_blank 链接点击，改成当前窗口导航。
  document.addEventListener('click', function (e) {
    var a = e.target && e.target.closest ? e.target.closest('a') : null;
    if (!a) { return; }
    var t = (a.target || a.getAttribute('target') || '').toLowerCase();
    if (t === '_blank' || t === 'new' || t === 'window') {
      e.preventDefault();
      e.stopPropagation();
      if (a.href) { window.location.href = a.href; }
    }
  }, true);

  // 4) 视口驱动的视频并发控制：保留视频，只砍掉多路并发预加载。
  //    关键：React 常在 video 元素已入 DOM 后才设置 src（或切换 src），
  //    只监听 childList 会漏掉这种「后设 src」，导致第 2 路视频偷偷加载，
  //    触发 WebKitGTK 2.50.4 的 GStreamer 多路管道死锁（主线程卡 futex_wait_queue）。
  //    因此同时监听 src 属性变化，一旦非活跃视频拿到 src 就立刻剥离。
  var MAX_ACTIVE = 1;
  var activeVideo = null;
  var io = null;

  // 剥离 src：只清 attribute（不写 v.src=''，那在 WebKit 会解析成当前页 URL 反而更糟）。
  // __museStripping 防止 removeAttribute 触发的 mutation 形成反馈循环。
  function stripSrc(v) {
    if (v.__museStripping) { return; }
    v.__museStripping = 1;
    try { v.pause(); } catch (e) {}
    var s = v.getAttribute('src');
    if (s && String(s).indexOf('data-muse') !== 0) {
      v.setAttribute('data-muse-src', s);
    }
    try { v.removeAttribute('src'); } catch (e) {}
    try { v.load(); } catch (e) {}
    setTimeout(function () { v.__museStripping = 0; }, 0);
  }

  function release(v) {
    if (v === activeVideo) { activeVideo = null; }
    stripSrc(v);
    try { v.load(); } catch (e) {}
  }

  // 拦截 src property 的 setter：React 用 video.src = url 时不触发 attribute mutation，
  // 只有 defineProperty 才能在设置瞬间拦住第 2 路视频源。
  function patchSrcProperty(v) {
    if (v.__museSrcPatched) { return; }
    v.__museSrcPatched = 1;
    var proto = Object.getPrototypeOf(v);
    var desc = Object.getOwnPropertyDescriptor(proto, 'src');
    if (!desc || !desc.set) { return; }
    Object.defineProperty(v, 'src', {
      configurable: true,
      enumerable: desc.enumerable,
      get: function () { return desc.get.call(this); },
      set: function (val) {
        // 激活中的视频放行；其它视频的 src 写入一律只存不加载。
        if (this === activeVideo || this.__museActivating || this.__museStripping) {
          desc.set.call(this, val);
        } else {
          this.setAttribute('data-muse-src', String(val));
        }
      }
    });
  }

  function tame(v) {
    if (v.__museTamed) { return; }
    v.__museTamed = 1;
    v.preload = 'none';
    stripSrc(v);
    patchSrcProperty(v);
    io.observe(v);
  }

  function activate(v) {
    if (activeVideo && activeVideo !== v) { release(activeVideo); }
    var s = v.getAttribute('data-muse-src');
    if (s) {
      // 标记激活中，避免 observer 把刚设的 src 又剥离掉。
      v.__museActivating = 1;
      v.src = s;
      v.removeAttribute('data-muse-src');
      setTimeout(function () { v.__museActivating = 0; }, 0);
    }
    try { v.play().catch(function () {}); } catch (err) {}
    activeVideo = v;
  }

  function init() {
    io = new IntersectionObserver(function (entries) {
      entries.forEach(function (e) {
        var v = e.target;
        if (e.isIntersecting) {
          if (v === activeVideo) { return; }
          activate(v);
        } else if (v === activeVideo) {
          release(v);
        }
      });
    }, { rootMargin: '80px' });

    document.querySelectorAll('video').forEach(tame);

    // 同时监听 childList（新 video 入 DOM）与 src 属性（后设/切换 src）。
    var mo = new MutationObserver(function (muts) {
      muts.forEach(function (m) {
        if (m.type === 'childList') {
          Array.prototype.forEach.call(m.addedNodes, function (n) {
            if (n.nodeType !== 1) { return; }
            if (n.matches && n.matches('video')) { tame(n); }
            if (n.querySelectorAll) {
              Array.prototype.forEach.call(n.querySelectorAll('video'), tame);
            }
          });
        } else if (m.type === 'attributes' && m.attributeName === 'src') {
          var v = m.target;
          if (v && v.tagName === 'VIDEO' && v !== activeVideo && !v.__museActivating && !v.__museStripping) {
            // 非活跃视频拿到 src：立即剥离，阻止第 2 路管道建立。
            stripSrc(v);
          }
        }
      });
    });
    mo.observe(document.documentElement, {
      childList: true, subtree: true,
      attributes: true, subtree: true, attributeFilter: ['src']
    });
  }

  // 5) 粘贴图片补丁：WebKitGTK 2.50.4 的 paste 事件拿不到系统剪贴板图片。
  //    当页面自己的 clipboardData 没有图片时，从 Rust 侧读剪贴板 PNG，
  //    构造成 File 后派发一个带文件的 paste 事件给当前焦点元素。
  (function () {
    function base64ToFile(b64) {
      var bin = atob(b64);
      var len = bin.length;
      var bytes = new Uint8Array(len);
      for (var i = 0; i < len; i++) { bytes[i] = bin.charCodeAt(i); }
      return new File([bytes], 'pasted-' + Date.now() + '.png', { type: 'image/png' });
    }

    function hasImage(dt) {
      if (!dt || !dt.items) { return false; }
      for (var i = 0; i < dt.items.length; i++) {
        if (dt.items[i].kind === 'file' && String(dt.items[i].type).indexOf('image/') === 0) { return true; }
      }
      return false;
    }

    function isEditable(el) {
      if (!el) { return false; }
      var tag = (el.tagName || '').toLowerCase();
      return tag === 'textarea' || tag === 'input' || el.isContentEditable === true;
    }

    document.addEventListener('paste', function (e) {
      // 页面已拿到图片 → 不干预。
      if (hasImage(e.clipboardData)) { return; }
      var target = e.target;
      if (!isEditable(target)) { return; }
      // 只在系统剪贴板确实有图片时才接管。
      if (!window.__tauri_internals__ || !window.__tauri_internals__.invoke) { return; }
      e.preventDefault();
      window.__tauri_internals__.invoke('read_clipboard_image').then(function (b64) {
        if (!b64) { return; }
        var file = base64ToFile(b64);
        var dt = new DataTransfer();
        dt.items.add(file);
        // 派发带文件的 paste 事件，让 React 的 onPaste 走正常图片上传流程。
        var ev = new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true });
        target.dispatchEvent(ev);
      }).catch(function () {});
    }, true);
  })();

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init, { once: true });
  } else {
    init();
  }

})();
"#;

/// 注入到所有 frame（含 HTML 预览 iframe）的最小 Navigation API 兼容层。
///
/// WebKitGTK 2.50.4 没有 Navigation API；muse.ai 的 HTML 预览壳用
/// `window.navigation.addEventListener("navigate", ...)` 安装导航守卫，
/// 缺失时会报 `navigation_guard_unavailable` 并显示「此浏览器不支持 HTML 预览」。
pub const NAV_SHIM_JS: &str = r#"
(function () {
  if (window.navigation && typeof window.navigation.addEventListener === 'function') { return; }
  var navListeners = {};
  window.navigation = {
    addEventListener: function (type, fn) {
      if (!navListeners[type]) { navListeners[type] = []; }
      navListeners[type].push(fn);
    },
    removeEventListener: function (type, fn) {
      var arr = navListeners[type];
      if (!arr) { return; }
      var i = arr.indexOf(fn);
      if (i >= 0) { arr.splice(i, 1); }
    },
    dispatchEvent: function (ev) {
      var arr = navListeners[ev && ev.type];
      if (!arr) { return true; }
      for (var i = 0; i < arr.length; i++) { arr[i].call(window.navigation, ev); }
      return true;
    },
    entries: function () { return []; }
  };
})();
"#;
