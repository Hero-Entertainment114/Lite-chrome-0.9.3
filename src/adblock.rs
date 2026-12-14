use url::Url;

const BLOCKED_DOMAINS: &[&str] = &[
    "doubleclick.net",
    "ad.doubleclick.net",
    "pagead.l.doubleclick.net",
    "googlesyndication.com",
    "pagead2.googlesyndication.com",
    "tpc.googlesyndication.com",
    "googleadservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "adservice.google.com",
    "adservice.google.com.vn",
    "imasdk.googleapis.com",
    "fundingchoicesmessages.google.com",
    "ads.youtube.com",
    "facebook.net",
    "connect.facebook.net",
    "ads.twitter.com",
    "static.ads-twitter.com",
    "analytics.twitter.com",
    "analytics.tiktok.com",
    "mc.yandex.ru",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "adnxs.com",
    "scorecardresearch.com",
    "quantserve.com",
    "hotjar.com",
    "mixpanel.com",
    "segment.io",
    "amplitude.com",
    "mgid.com",
    "adroll.com",
    "zedo.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "adsterra.com",
    "exoclick.com",
    "trafficjunky.net",
    "admicro.vn",
    "vcmedia.vn",
    "eclick.vn",
    "ants.vn",
    "novanet.vn",
    "polyad.net",
    "amazon-adsystem.com",
    "media.net",
    "adform.net",
    "smartadserver.com",
    "teads.tv",
    "revcontent.com",
    "doubleverify.com",
    "moatads.com",
    "adsafeprotected.com",
    "casalemedia.com",
    "bidswitch.net",
    "indexexchange.com",
    "sharethrough.com",
    "highperformanceformat.com",
    "effectivegatecpm.com",
];

/// Script chặn quảng cáo tầng mạng (fetch/XHR/beacon/script/iframe/img) + MutationObserver + CSS cosmetic filter + YouTube AdSkip
pub const ADBLOCK_INIT_JS: &str = r#"(function(){
  if (window.__litechromeAdblock) return;
  window.__litechromeAdblock = true;
  let enabled = true;
  let cosmeticObserver = null;
  let youtubeTimer = null;

  const BAD = [
    'doubleclick.net','googlesyndication.com','googleadservices.com',
    'google-analytics.com','googletagmanager.com','adservice.google.com','adservice.google.com.vn',
    'imasdk.googleapis.com','fundingchoicesmessages.google.com','ads.youtube.com',
    'taboola.com','outbrain.com','criteo.com','pubmatic.com','rubiconproject.com',
    'openx.net','adnxs.com','mgid.com','adroll.com','popads.net','popcash.net',
    'propellerads.com','adsterra.com','exoclick.com','hotjar.com','scorecardresearch.com',
    'analytics.tiktok.com','mc.yandex.ru','zedo.com','trafficjunky.net',
    'admicro.vn','eclick.vn','ants.vn','novanet.vn','polyad.net',
    'amazon-adsystem.com','media.net','adform.net','smartadserver.com','teads.tv',
    'revcontent.com','doubleverify.com','moatads.com','adsafeprotected.com',
    'casalemedia.com','bidswitch.net','highperformanceformat.com','effectivegatecpm.com'
  ];
  const BAD_SET = new Set(BAD);

  let pendingReport = 0;
  let reportTimer = null;
  const reportBlock = () => {
    pendingReport++;
    if (!reportTimer) {
      reportTimer = setTimeout(() => {
        const n = pendingReport;
        pendingReport = 0;
        reportTimer = null;
        try { window.ipc.postMessage(JSON.stringify({ type: 'ad_blocked', tab_id: window.__litechromeTabId || 0, count: n })); } catch(_){}
      }, 700);
    }
  };

  const isBad = (u) => {
    if (!enabled || !u || typeof u !== 'string') return false;
    let parsed;
    try { parsed = new URL(u, location.href); } catch (_) { return false; }
    const host = parsed.hostname.toLowerCase();
    if (BAD_SET.has(host)) return true;
    // Check hostname suffixes using a Set instead of scanning the whole block
    // list for every fetch/XHR. This path is exercised heavily by SPAs.
    let dot = host.indexOf('.');
    while (dot !== -1) {
      if (BAD_SET.has(host.slice(dot + 1))) return true;
      dot = host.indexOf('.', dot + 1);
    }
    const onYoutube = host === 'youtube.com' || host.endsWith('.youtube.com');
    if (onYoutube && (
      parsed.pathname.startsWith('/api/stats/ads') ||
      parsed.pathname.startsWith('/pagead/') ||
      parsed.pathname.startsWith('/ptracking')
    )) return true;
    return false;
  };

  // 1. Chặn fetch, XHR & sendBeacon
  const origFetch = window.fetch;
  if (origFetch) {
    window.fetch = function(input) {
      const u = typeof input === 'string' ? input : (input && input.url);
      if (isBad(u)) { reportBlock(); return Promise.resolve(new Response(null, { status: 204 })); }
      return origFetch.apply(this, arguments);
    };
  }
  const origOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function(method, url) {
    if (isBad(url)) { this.__blocked = true; reportBlock(); return; }
    return origOpen.apply(this, arguments);
  };
  const origSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.send = function() {
    if (this.__blocked) return;
    return origSend.apply(this, arguments);
  };
  if (navigator.sendBeacon) {
    const origBeacon = navigator.sendBeacon.bind(navigator);
    navigator.sendBeacon = function(url, data) {
      if (isBad(url)) { reportBlock(); return true; }
      return origBeacon(url, data);
    };
  }

  // 2. Chặn URL quảng cáo ở setter chuyên biệt. Không bọc toàn cục
  // document.createElement / Element.setAttribute vì đây là các API hot-path
  // được React/Vue và nhiều trang nặng gọi hàng nghìn lần.
  const origCreate = document.createElement.bind(document);
  const patchSrcSetter = (proto) => {
    try {
      const desc = Object.getOwnPropertyDescriptor(proto, 'src');
      if (!desc || typeof desc.set !== 'function' || !desc.configurable) return;
      Object.defineProperty(proto, 'src', {
        configurable: true,
        enumerable: desc.enumerable,
        get() { return desc.get ? desc.get.call(this) : ''; },
        set(value) {
          if (isBad(String(value))) { reportBlock(); return; }
          desc.set.call(this, value);
        }
      });
    } catch (_) {}
  };
  const patchSrcSetAttribute = (proto) => {
    try {
      if (!proto || typeof proto.setAttribute !== 'function') return;
      const original = proto.setAttribute;
      Object.defineProperty(proto, 'setAttribute', {
        configurable: true,
        writable: true,
        value(name, value) {
          if (name && String(name).toLowerCase() === 'src' && isBad(String(value))) {
            reportBlock();
            return;
          }
          return original.call(this, name, value);
        }
      });
    } catch (_) {}
  };
  patchSrcSetter(window.HTMLScriptElement && HTMLScriptElement.prototype);
  patchSrcSetter(window.HTMLIFrameElement && HTMLIFrameElement.prototype);
  patchSrcSetter(window.HTMLImageElement && HTMLImageElement.prototype);
  patchSrcSetAttribute(window.HTMLScriptElement && HTMLScriptElement.prototype);
  patchSrcSetAttribute(window.HTMLIFrameElement && HTMLIFrameElement.prototype);
  patchSrcSetAttribute(window.HTMLImageElement && HTMLImageElement.prototype);

  // 3. Cosmetic filter + MutationObserver loại bỏ iframe/script quảng cáo tĩnh trong HTML
  const injectCosmetic = () => {
    if (!enabled || document.getElementById('__litechrome_adblock_css')) return;
    const target = document.head || document.documentElement;
    if (!target) return;
    const style = origCreate('style');
    style.id = '__litechrome_adblock_css';
    style.textContent = `
      ins.adsbygoogle, .adsbygoogle, [id^="google_ads_"], [id^="div-gpt-ad"],
      iframe[src*="doubleclick"], iframe[src*="googlesyndication"], iframe[src*="admicro"], iframe[src*="eclick"],
      iframe[id*="google_ads"], div[data-google-query-id],
      .ytp-ad-module, .ytp-ad-overlay-container, .ytp-ad-text-overlay,
      #player-ads, #masthead-ad, ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer,
      ytd-banner-promo-renderer, ytd-display-ad-renderer, ytd-promoted-sparkles-web-renderer,
      [class*="ad-banner"], [class*="ads-container"], [class*="ad-slot"], [class*="adsbox"],
      .banner-ads, .quang-cao, [id*="quangcao"], [data-ad-slot] {
        display: none !important; visibility: hidden !important; height: 0 !important; min-height: 0 !important;
      }
    `;
    target.appendChild(style);
  };
  if (document.head || document.documentElement) {
    injectCosmetic();
  } else {
    document.addEventListener('DOMContentLoaded', injectCosmetic, { once: true });
  }

  try {
    // Coalesce SPA mutation bursts into idle work rather than consuming a
    // slice of every animation frame. This keeps layout, scroll and input
    // responsive on busy pages such as video sites and large SPAs.
    const pendingAdNodes = [];
    let pendingAdCursor = 0;
    let adScanScheduled = false;
    const scheduleAdScan = () => {
      if (adScanScheduled || pendingAdCursor >= pendingAdNodes.length) return;
      adScanScheduled = true;
      const processBatch = (deadline) => {
        adScanScheduled = false;
        if (!enabled) {
          pendingAdNodes.length = 0;
          pendingAdCursor = 0;
          return;
        }
        let budget = 48;
        while (pendingAdCursor < pendingAdNodes.length && budget-- > 0) {
          if (deadline && !deadline.didTimeout && deadline.timeRemaining() < 1.5) break;
          const node = pendingAdNodes[pendingAdCursor++];
          if (!node || node.nodeType !== 1 || !node.isConnected) continue;
          const tag = node.tagName;
          if ((tag === 'SCRIPT' || tag === 'IFRAME' || tag === 'IMG') && isBad(node.src || node.getAttribute('src'))) {
            node.remove();
            reportBlock();
          }
        }
        if (pendingAdCursor >= pendingAdNodes.length) {
          pendingAdNodes.length = 0;
          pendingAdCursor = 0;
        } else if (pendingAdCursor > 128) {
          pendingAdNodes.splice(0, pendingAdCursor);
          pendingAdCursor = 0;
        }
        if (pendingAdCursor < pendingAdNodes.length) scheduleAdScan();
      };
      if (typeof window.requestIdleCallback === 'function') {
        window.requestIdleCallback(processBatch, { timeout: 700 });
      } else {
        window.setTimeout(() => processBatch(null), 80);
      }
    };
    cosmeticObserver = new MutationObserver((muts) => {
      for (const m of muts) {
        for (const node of m.addedNodes) {
          if (node && node.nodeType === 1 && pendingAdNodes.length < 512) {
            pendingAdNodes.push(node);
          }
        }
      }
      scheduleAdScan();
    });
    if (document.documentElement) {
      cosmeticObserver.observe(document.documentElement, { childList: true, subtree: true });
    } else {
      document.addEventListener('DOMContentLoaded', () => {
        if (document.documentElement && enabled && cosmeticObserver) {
          cosmeticObserver.observe(document.documentElement, { childList: true, subtree: true });
        }
      }, { once: true });
    }
  } catch(_){}

  // 4. Tự động bỏ qua quảng cáo YouTube; giảm tần suất kiểm tra và dừng khi tắt AdBlock.
  const runYoutubeAdSkip = () => {
    if (!enabled || document.visibilityState === 'hidden') return;
    const player = document.getElementById('movie_player');
    const isAd = player && (player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting'));
    if (isAd) {
      const video = document.querySelector('video.html5-main-video');
      if (video && Number.isFinite(video.duration) && video.duration > 0 && video.currentTime < video.duration - 0.2) {
        // Never mute the media element: that state can leak into the actual
        // video after an ad segment ends.
        video.currentTime = video.duration;
        reportBlock();
      }
    }
    const skipBtn = document.querySelector('.ytp-ad-skip-button, .ytp-skip-ad-button, .ytp-ad-skip-button-modern, .ytp-ad-overlay-close-button');
    if (skipBtn) {
      skipBtn.click();
      reportBlock();
    }
  };
  const updateYoutubeTimer = () => {
    const shouldRun = enabled && document.visibilityState !== 'hidden' && (location.hostname === 'youtube.com' || location.hostname.endsWith('.youtube.com'));
    if (shouldRun && !youtubeTimer) youtubeTimer = setInterval(runYoutubeAdSkip, 1500);
    else if (!shouldRun && youtubeTimer) {
      clearInterval(youtubeTimer);
      youtubeTimer = null;
    }
  };
  document.addEventListener('visibilitychange', updateYoutubeTimer);

  window.__litechromeSetAdblockEnabled = (value) => {
    enabled = !!value;
    if (enabled) {
      injectCosmetic();
      if (cosmeticObserver && document.documentElement) {
        cosmeticObserver.observe(document.documentElement, { childList: true, subtree: true });
      }
    } else {
      const style = document.getElementById('__litechrome_adblock_css');
      if (style) style.remove();
      if (cosmeticObserver) cosmeticObserver.disconnect();
    }
    updateYoutubeTimer();
  };
  updateYoutubeTimer();
})();"#;

pub struct AdBlocker {
    pub enabled: bool,
    pub blocked_count: usize,
}

impl AdBlocker {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            blocked_count: 0,
        }
    }

    pub fn should_block(&mut self, raw_url: &str) -> bool {
        if !self.enabled {
            return false;
        }
        let Ok(parsed) = Url::parse(raw_url) else {
            return false;
        };
        let Some(host) = parsed.host_str() else {
            return false;
        };
        let host_lower = host.to_ascii_lowercase();
        let matched = BLOCKED_DOMAINS.iter().any(|&domain| {
            host_lower == domain
                || (host_lower.len() > domain.len()
                    && host_lower.ends_with(domain)
                    && host_lower.as_bytes()[host_lower.len() - domain.len() - 1] == b'.')
        });

        if matched {
            self.blocked_count += 1;
        }
        matched
    }
}
