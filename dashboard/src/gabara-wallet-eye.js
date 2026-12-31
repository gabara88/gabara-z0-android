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
  function mountClassic(host) {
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

  // Keep the existing read-only mount / setState / destroy contract.
  // If the WebView has no working 2D canvas, retain the old SVG indicator.
  function mount(host) {
    if (instances.has(host)) return instances.get(host);
    const canvas = document.createElement("canvas");
    canvas.className = "gabara-iris";
    canvas.setAttribute("aria-hidden", "true");
    canvas.setAttribute("role", "presentation");
    let eye;
    try {
      eye = makeEye(canvas, 0.75);
    } catch (err) {
      return mountClassic(host);
    }
    let last = "unknown", gone = false;
    function setState(state, animate = true) {
      if (gone) return;
      const next = document.hidden ? "unknown" : state;
      if (animate && last === next && (next === "locked" || next === "unlocked")) return;
      const flip = (last === "locked" && next === "unlocked") ||
                   (last === "unlocked" && next === "locked");
      eye.show(next === "unlocked", !!animate && flip);
      last = next;
    }
    function onHidden() {
      if (document.hidden) setState("unknown", false);
    }
    function destroy() {
      if (gone) return;
      gone = true;
      document.removeEventListener("visibilitychange", onHidden);
      eye.dispose();
      canvas.remove();
      instances.delete(host);
    }
    host.appendChild(canvas);
    document.addEventListener("visibilitychange", onHidden);
    const api = Object.freeze({setState, destroy});
    instances.set(host, api);
    return api;
  }
 // Cache the procedural pigment and lashes across navigation. This layer
 // never stores a wallet state or the pixels of the visible eye.
 let pigment;
 function makeEye(surface,s=0.75){
   const w=560,h=320,pi=Math.PI,twopi=2*pi;
   const cx=280,cy=158,range=213,radius=91;
   const reuse=pigment && pigment.scale===s;
   const layer=reuse ? pigment.layer : document.createElement("canvas");
   surface.width=Math.round(w*s);
   surface.height=Math.round(h*s);
   if(!reuse){ layer.width=surface.width;layer.height=surface.height; }
   const ctx=surface.getContext("2d"),b=layer.getContext("2d");
   const clip=v=>Math.min(Math.max(v,0),1);
   const smooth=v=>{v=clip(v);return v*v*(3-2*v)};
   const exp=Math.exp,sin=Math.sin,cos=Math.cos;
   function gradient(g,stops){
     for(const [pos,col] of stops)g.addColorStop(pos,col);
     return g;
   }
   function spot(p,x,y,rx,ry,color,angle=0){
     p.save();p.translate(x,y);p.rotate(angle);p.scale(rx,ry);
     const g=p.createRadialGradient(0,0,0,0,0,1);g.addColorStop(0,color);g.addColorStop(1,color.slice(0,7)+"00");
     p.fillStyle=g;p.fillRect(-1,-1,2,2);p.restore()
   }
   function oval(p,x,y,rx,ry,c,a=0){
     p.beginPath();p.ellipse(x,y,rx,ry,a,0,twopi);p.fillStyle=c;p.fill()
   }
   const lashes=reuse ? pigment.lashes : [];
   if(!reuse){
     let seed=74813;
     const random=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/4294967296};
     const samples=new Float32Array(65536);
     for(let k=0;k<samples.length;k++)samples[k]=random()*2-1;
     function n(x,y,P){
       const a=Math.floor(x),q=Math.floor(y),f=smooth(x-a),t=smooth(y-q);
       const ia=((a%P)+P)%P,ib=(ia+1)%P;
       const u=(q*779)&65535,v=(u+779)&65535;
       return (samples[(u+ia)&65535]*(1-f)+samples[(u+ib)&65535]*f)*(1-t)+(samples[(v+ia)&65535]*(1-f)+samples[(v+ib)&65535]*f)*t;
     }
     b.setTransform(s,0,0,s,Math.round(cx*s),Math.round(cy*s));
     const base=gradient(b.createRadialGradient(-8,16,55,0,-20,239),[
      [0,"#b3ddd9"],[.15,"#97c2c4"],[.42,"#64939e"],[.68,"#315e72"],[.9,"#103246"],[1,"#02101c"]
     ]);
     b.fillStyle=base;b.fillRect(-range-6,-110,2*range+12,220);
     spot(b,130,0,97,56,"#defbff73",-.37);spot(b,-119,3,66,56,"#edfff96e",.3);
     for(let side of [-1,1]){
      for(let k=0;k<65;k++){
       let x=side*(198+random()*12),y=(random()-.42)*104;
       let lengths=6+random()*24;
       b.beginPath();b.moveTo(x,y);
       for(let j=0;j<lengths;j++){
         let xx=x-side*random()*6,yy=y+(random()-.5)*9;
         b.quadraticCurveTo((xx+x)/2,y+random()*6-3,xx,yy);x=xx;y=yy
       }
       b.lineWidth=.3+random()*.62;b.strokeStyle=k%4?"#13384825":"#b2f1ec47";b.stroke()
      }
     }
     const size=Math.ceil(radius*s)+1,X=Math.round(cx*s)-size,Y=Math.round(cy*s)-size;
     const field=b.getImageData(X,Y,size*2,size*2);
     for(let j=0;j<2*size;j++)for(let i=0;i<size*2;i++){
      const x=(i-size+.5)/(radius*s),y=(j-size+.5)/(radius*s);
      const r=Math.sqrt(x*x+y*y);
      if(r>=1)continue;
      const theta=Math.atan2(y,x);
      const raw=.5+theta/twopi;
      const a=raw+.0025*n(raw*32,r*5,32)+.0016*n(raw*11,11*r,11)+.002*sin(3*theta+1.5*r)+.0007*n(raw*170,7*r,170);
      const rays=(groups,depth,shift)=>n(a*groups+shift,r*depth+shift,groups);
      const rad=r+.014*rays(37,6,9)+.012*rays(18,4,22);
      const fray=rays(68,8,11)*.031+rays(155,7,1)*.012;
      const coll=.512+.032*sin(theta*8+1)+.032*n(21*raw,31,21)+.027*n(raw*47,7,47)+fray;
      const pupil=.357+.0025*n(75*raw,23,75);
      const band=rad-coll;
      let structure=.28*rays(64,3,1)+.25*rays(174,4,4)+.32*rays(390,4,8)+.17*rays(522,13,8)+.18*rays(890,21,5)+.10*rays(250,46,14);
      const folds=(cos(113*rad+6*rays(21,3,0))*.03+cos(203*rad+9*rays(31,3,15))*.042)*smooth((r-.61)*8);
      const filament=1.25*structure+.09*sin(382*a*twopi+7*r+2*rays(81,8,1))+folds;
      const crest=exp(-Math.abs(band)*39)*(.51+.33*rays(68,22,13));
      const voids=smooth((-rays(74,12,11)-.26)*2.8)*exp(-Math.abs(band)*12);
      const valleys=.55*exp(-Math.abs(band+.042)*40)+.19*exp(-Math.abs(band-.052)*34);
      const depth=.65+.22*sin(theta-.8)-.08*rays(19,4,9);
      let power=depth+.22*(1-r)+filament+crest-valleys-voids*.72;
      const lum=smooth((1-r)*6.3)*smooth((r-pupil)*24);
      power=Math.max(.013,power)*lum;
      const cyan=smooth((r-.5)*8);
      const warm=(.46+.3*sin(theta*7)+.3*rays(22,11,1))*exp(-Math.abs(band+.06)*9);
      let R=3+power*(13+warm*170)+120*Math.pow(Math.max(0,power-.75),1.16);
      let G=22+power*(163+warm*36+13*cyan);
      let B=35+power*(135+cyan*22-warm*80);
      const black=smooth((pupil+.018-r)*230);
      R=R*(1-black)+black*2;G=G*(1-black)+black*6;B=B*(1-black)+black*12;
      const shade=.72+.28*smooth((y+.65)*1.6);
      const u=(i+j*2*size)*4;
      const aa=smooth((1-r)*110),v=2*(random()-.5);
      for(let k=0;k<3;k++){
        let rgb=k===0?R:k===1?G:B;
        field.data[u+k]=field.data[u+k]*(1-aa)+(rgb*shade+v)*aa
      }
     }
     b.save();b.setTransform(1,0,0,1,0,0);b.putImageData(field,X,Y);b.restore();
     b.save();b.beginPath();b.arc(0,0,radius,0,twopi);b.clip();
     spot(b,-29,-40,78,48,"#82f3ff49",-.3);spot(b,3,55,88,29,"#24d7db33");
     for(let i=0;i<96;i++){
       let a=random()*twopi,r=36+random()*46;
       oval(b,r*cos(a),r*sin(a),.2+random()*1.1,.16+random()*.93,random()<.35?"#020e16b3":"#e1fff87f",a);
     }
     const glass=gradient(b.createLinearGradient(0,-74,0,1),[[0,"#91d9ff26"],[.55,"#dffaff17"],[1,"#c8fcff00"]]);
     b.fillStyle=glass;b.beginPath();b.moveTo(-85,-6);b.quadraticCurveTo(0,-42,86,-9);b.lineTo(88,-88);b.lineTo(-82,-86);b.fill();
     spot(b,-35,-27,39,24,"#abffff76",-.5);
     for(let i=0;i<3;i++){
      b.save();b.translate(-34,-29);b.rotate(-.41);b.transform(1,.02,-.19,1,0,0);
      let x=i*10-16,y=i===0?-6:-8;
      b.fillStyle=["#ebffffe0","#fffffffb","#ebffff7e"][i];
      b.beginPath();b.moveTo(x+2,y);b.lineTo(x+9,y-.9);b.lineTo(x+7.7,6);b.lineTo(x,8.2);b.closePath();b.fill();b.restore()
     }
     oval(b,-15,-17,3.6,3.1,"#f4fffff5");
     oval(b,-8,-21,1.35,1.24,"#ffffffcc");
     oval(b,48,21,8,2.4,"#c6faffad",-.87);
     oval(b,54,11,2.2,1.25,"#c6faffbd",-.8);
     for(let k=0;k<140;k++){
      let a=random()*1.16+.52,r=79+random()*5;
      oval(b,cos(a)*r,sin(a)*r,.45+random()*.85,random()*.54,"#c6fbff74",a+pi/2)
     }
     b.restore();
     for(let i=0;i<126;i++)lashes.push([i/126*2-1+random()*.012,random(),random(),random()]);
     pigment={scale:s,layer,lashes};
   }
   const lineGradient=(...cols)=>gradient(ctx.createLinearGradient(-range,0,range,0),cols.map((v,i)=>[i/(cols.length-1),v]));
   function render(p){
    ctx.setTransform(1,0,0,1,0,0);ctx.clearRect(0,0,surface.width,surface.height);
    ctx.setTransform(s,0,0,s,s*cx,Math.round(s*cy));
    const c=ctx;
    const openY=(t,top)=>{
     const f=Math.pow(Math.max(0,1-t*t),.92);
     const edge=4-12*t-2*sin(t*3);
     const corner=5*exp(-Math.pow((t+.908)*19,2));
     const shut=edge+f*39-2+corner*(top?.4:.8);
     const move=top?-79*(1-.185*t)-6*cos(2.6*t):64*(1+.185*t)+4*cos(t*2.5);
     const opened=edge+f*move+corner*(top?-.45:1.0);
     return shut+(opened-shut)*p+corner*(top?.2:-.2)*(1-p)
    };
    function curve(top,inset,begin=-1,end=1){
      for(let k=0;k<=138;k++){
       let t=begin+(end-begin)*k/138;
       let y=openY(t,top)+inset*(.11+.89*(1-t*t));
       if(k)c.lineTo(t*range,y);else c.moveTo(t*range,y)
      }
    }
    function line(top,inset,stroke,width,begin=-1,end=1){
      c.beginPath();curve(top,inset,begin,end);c.strokeStyle=stroke;c.lineWidth=width;c.stroke()
    }
    function luminous(top,inset,clr,full){
      for(let i=6;i>0;i--){c.globalAlpha=full*.12*(7-i)/6;line(top,inset,clr,i*i*1.1)}
      c.globalAlpha=1
    }
    const black=lineGradient("#06102100","#020a13","#01070f","#020914","#040c1300");
    const aqua=lineGradient("#54fff42b","#a1f6f6","#51dedb","#a8fcff","#62fff531");
    const extra=lineGradient("#36dfff00","#28eae790","#4febf256","#22d8e4a4","#22f1e500");
    const dark=lineGradient("#1a4e6300","#153448","#0a2231","#18394c","#163a4400");
    spot(c,0,-9,249,133,"#010712ee");
    spot(c,-6,4,235,124,p>.5?"#22fdea4f":"#18def535");
    c.lineCap="round";
    if(p>.001){
     c.save();c.beginPath();curve(true,0);
     for(let k=140;k>=0;k--){let t=k/70-1;c.lineTo(range*t,openY(t,false))}
     c.closePath();c.clip();
     c.drawImage(layer,-cx,-cy,w,h);
     for(let k=0;k<14;k++){
      line(true,0,"#00091d1a",4+k*4.3);
      line(false,0,"#00132614",2+k*1.75)
     }
     line(false,-4,"#cbfffcd9",1.85,-.77,.79);
     line(false,-6.8,"#8fdadc8c",.9,-.91,.92);
     c.restore()
    }
    const fold=-18-7*p;
    luminous(true,fold,"#19c9e5",.42);
    line(true,fold,black,5,-.96,1);
    line(true,fold-2,extra,1.15,-.95,.99);
    line(true,fold-9,extra,.48,-.81,.87);
    line(false,15,dark,4,-.87,.88);
    line(false,19,extra,1,-.92,.85);
    luminous(false,1,"#46f3ec",.82);
    line(false,0,black,7);line(false,1,aqua,1.9);
    line(false,5,extra,1.25);
    for(const [t,r1,r2,r3] of lashes){
      if(t<-.91||t>.99)continue;
      const u=Math.sqrt(1-t*t);
      const x=range*t;
      const l=(12+26*r1)*Math.pow(u,.5)*(.75+.5*t);
      const y=openY(t,true),d=(t+.29)*l*(.45+.58*r2);
      const h1=l*(.7+r2*.52)*(1-2*p);
      c.beginPath();c.moveTo(x-1.3,y-.5);c.quadraticCurveTo(x+d*.45,y+h1*.6,x+d*1.26+3*r3,y+h1);
      c.quadraticCurveTo(x+d*.5+1.45,y+h1*.66,x+1.3,y+1);
      c.fillStyle=r1>.3?"#010814dc":"#061022ba";c.fill();
      if(r3>.7){
        c.beginPath();c.moveTo(x,y-.5);c.quadraticCurveTo(x+d*.43,y+h1*.64,x+d*1.26+3*r3,y+h1);
        c.lineWidth=.56;c.strokeStyle="#80e7e966";c.stroke()
      }
      if(p>.4&&r3<.58){
        const y2=openY(t,false);
        c.beginPath();c.moveTo(x,y2+3);c.quadraticCurveTo(x+2,y2+6,x+d*.62,y2+l*.56+3);
        c.lineWidth=.5+r3*2;c.strokeStyle="#010710b3";c.stroke()
      }
    }
    line(true,-1,black,8+3*p);
    luminous(true,-3,"#0df6e4",.85);
    line(true,-3,aqua,1.5);
    line(true,-6,extra,1.6);
    if(p<1){c.globalAlpha=1-p;line(true,-1,"#e5ffff",1.5,-.8,.85);c.globalAlpha=1}
    for(let side of [-1,1]){
      const u=side*range,vy=openY(side,true);
      spot(c,u,vy,55,22,"#31f4ee86");spot(c,u,vy,9,7,"#81fbffff");
      spot(c,u,vy,59,1.6,"#b4fffefa");oval(c,u,vy,1.8,1.8,"#e5ffff")
    }
    if(p<1){
     c.save();c.globalAlpha=1-p;
     spot(c,0,7,96,31,"#35b4d03d");spot(c,9,39,73,9,"#37fff654");
     c.restore()
    }
   }
   let frame=0,current=0;
   render(current);
   function show(open,animate){
    const next=open?1:0;
    if(current===next && !frame)return;
    if(frame){ cancelAnimationFrame(frame); frame=0; }
    if(!animate || (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) || !window.requestAnimationFrame){
      current=next;render(current);return;
    }
    let from=current,start=performance.now();
    function step(time){
      let t=clip((time-start)/(open?380:255));
      current=from+(next-from)*smooth(t);
      render(current);
      frame=t<1?requestAnimationFrame(step):0
    }
    frame=requestAnimationFrame(step)
   }
   return {show,dispose(){if(frame)cancelAnimationFrame(frame);frame=0;}};
 }
  global.GabaraWalletEye = Object.freeze({mount});
})(window);
