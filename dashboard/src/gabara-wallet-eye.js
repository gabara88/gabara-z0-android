/* Gabara wallet status ornament. Local display only. No wallet access. */
(function (global) {
  'use strict';
  const ns = 'http://www.w3.org/2000/svg';
  const instances = new WeakMap();
  let seq = 0;
  function add(parent, tag, attrs) {
    const el = document.createElementNS(ns, tag);
    for (const [k, v] of Object.entries(attrs || {})) el.setAttribute(k, String(v));
    if (parent) parent.appendChild(el);
    return el;
  }
  function mount(host) {
    if (instances.has(host)) return instances.get(host);
    const prefix = 'gb-wallet-eye-' + (++seq) + '-';
    const url = key => 'url(#' + prefix + key + ')';
    const svg = add(null, 'svg', {
      xmlns: ns, viewBox: '0 0 128 128', width: '100%', height: '100%',
      'aria-hidden': 'true', focusable: 'false', 'pointer-events': 'none',
      preserveAspectRatio: 'xMidYMid meet'
    });
    const defs = add(svg, 'defs');
    function gradient(key, stops, radial) {
      const g = add(defs, radial ? 'radialGradient' : 'linearGradient',
        Object.assign({id: prefix + key}, radial || {x1:0, x2:0, y1:0, y2:1}));
      stops.forEach(([p, c]) => add(g,'stop',{offset:p,'stop-color':c}));
    }
    gradient('white', [[0,'#77999e'], [.2,'#cdded7'], [.48,'#fff9e8'], [.8,'#ede8d2'], [1,'#8faeae']]);
    gradient('iris', [[0,'#e4b94e'], [.39,'#c19038'], [.60,'#98973d'], [.85,'#617934'], [1,'#163d31']], {cx:'.49',cy:'.61',r:'.62'});
    gradient('rim', [[0,'#108f92'], [.56,'#46ebd5'], [1,'#bcfff2']]);
    const crop = add(defs, 'clipPath', {id: prefix+'opening'});
    const opening = add(crop,'path');
    const irisClip = add(defs, 'clipPath', {id: prefix+'irisclip'});
    add(irisClip,'circle',{cx:64,cy:63,r:21.8});
    // Black disk under the existing turquoise rim. The white G is an original vector path.
    add(svg,'circle',{cx:64, cy:64, r:64, fill:'#000000'});
    const mark = add(svg,'path',{d:'M72.05 36.50 A10.5 10.5 0 1 0 74.45 44.30 H64',
      stroke:'#ffffff','stroke-width':4.9,fill:'none','stroke-linecap':'butt','stroke-linejoin':'miter'});
    const body = add(svg,'g', {'clip-path':url('opening')});
    add(body, 'rect', {width:128,height:128,fill:url('white')});
    // Small capillaries live at the outer corners, clear of the pupil.
    add(body,'path',{d:'M19 48l6 9 6 2 4 5m-5-5 1-7 3-3M22 81l7-7 1-5 4-3M114 53l-9 6-7-1-5 4m8-3 3-8M114 78l-9-5-5 1-5-4',fill:'none',stroke:'#a97358','stroke-width':.8,opacity:.48,'stroke-linecap':'round'});
    const iris = add(body,'g');
    const disc = (cx,cy,r,fill) => add(iris, 'circle', {cx,cy,r,fill});
    disc(64,63,23.8,'#112c29');
    disc(64,63,21.8,url('iris'));
    const fibers = add(iris,'g',{'clip-path':url('irisclip'),fill:'none'});
    // Fixed, deterministic fibres. Only the lids move during a transition.
    for (let i=0; i<58; ++i) {
      const r = 10.2 + (i*23 % 13)*.32;
      const end = 18 + (i*17 % 9)*.53;
      add(fibers,'path',{d:'M64 '+(63-r)+' l'+((i%4-1.5)*.58)+' '+(r-end),
        transform:'rotate('+(i*360/58)+' 64 63)',stroke:['#203b1a','#ede982','#203829','#ffe47b'][i%4],
        'stroke-width':(i%3===0 ? 1.22 : .61),opacity:.48});
    }
    disc(64,63,11.8,'#58441c');
    disc(64,63,10.5,'#060f18');
    disc(72.5,54.2,4.6,'#fcfff5');
    disc(76.5,60.8,1.45,'#edfff2');
    disc(57,70.7,1.4,'#a8b688');
    const shadow = add(body, 'path', {fill:'none',stroke:'#061629','stroke-width':10,opacity:.21});
    const rim = add(svg,'path',{fill:'none',stroke:'#061927','stroke-linejoin':'round','stroke-width':4});
    const lid = add(svg,'path',{fill:'none',stroke:'#71fff0','stroke-width':3.2,'stroke-linecap':'round'});
    const lower = add(svg,'path',{fill:'none',stroke:'#64f5dd','stroke-width':1.35,'stroke-linecap':'round'});
    const lashes = add(svg,'path',{d:'M29 68.2l-3 5.6 M44 74.3l-1.8 6.4 M64 77v7 M84 74.3l1.8 6.4 M99 68.2l3 5.6',stroke:'#79f7df','stroke-linecap':'round','stroke-width':2.65,fill:'none'});
    let pos = 0, target = 0, frame = 0, disposed = false;
    const reduced = global.matchMedia('(prefers-reduced-motion: reduce)');
    function draw(t) {
      pos = t;
      // Fade the monogram before the upper eyelid reaches it.
      const fade = Math.min(1,t / .36);
      mark.setAttribute('opacity',String(1-fade*fade*(3-2*fade)));
      // A curved lid uncovers an undistorted iris through an SVG clipping path.
      const y = 61 + 3*t, high = 82.3 - 56.8*t, low = 82.3 + 14.4*t;
      const top = 'M14 '+y+' C43 '+high+' 85 '+high+' 114 '+y;
      const bottom = ' C85 '+low+' 43 '+low+' 14 '+y;
      const outline = top+bottom+'Z';
      opening.setAttribute('d',outline);
      shadow.setAttribute('d',top);
      rim.setAttribute('d',outline);
      lid.setAttribute('d',top);
      lid.setAttribute('stroke',t < .005 ? '#71fff0' : url('rim'));
      lower.setAttribute('d','M114 '+y+bottom);
      lower.setAttribute('opacity',String(.8*t));
      lashes.setAttribute('opacity',String(Math.max(0,1-t*4)));
      body.setAttribute('visibility', t < .005 ? 'hidden' : 'visible');
      lid.setAttribute('stroke-width',String(4.2-2*t));
    }
    function stop() {
      if (frame) global.cancelAnimationFrame(frame);
      frame = 0;
    }
    function setState(state, animate = true) {
      if (disposed) return;
      const next = !document.hidden && state === 'unlocked' ? 1 : 0;
      if (!animate || reduced.matches || document.hidden || (state !== 'locked' && state !== 'unlocked')) {
        stop();
        target = next;
        if (pos !== next) draw(next);
        return;
      }
      if (target === next && (frame || pos === next)) return;
      stop();
      target = next;
      const start = pos, time = global.performance.now();
      const duration = (target ? 430 : 270)*Math.max(.12, Math.abs(target-start));
      function step(now) {
        const f = Math.max(0,Math.min(1,(now-time)/duration));
        draw(f >= 1 ? target : start + (target-start)*f*f*(3-2*f));
        frame = f < 1 ? global.requestAnimationFrame(step) : 0;
      }
      frame = global.requestAnimationFrame(step);
    }
    function onHidden() {
      if (document.hidden) setState('unknown',false);
    }
    function destroy() {
      disposed = true;
      stop();
      document.removeEventListener('visibilitychange', onHidden);
      svg.remove();
      instances.delete(host);
    }
    draw(0);
    host.appendChild(svg);
    document.addEventListener('visibilitychange', onHidden);
    const api = Object.freeze({setState,destroy});
    instances.set(host,api);
    return api;
  }
  global.GabaraWalletEye = Object.freeze({mount});
})(window);
