"use strict";
/* Gabara Z0 dashboard themes (v3.2.0 theme pack, embedded into ui.js). Local procedural artwork
   on canvases only: no data fetching, authentication, signing, polling, storage or persistence is
   performed here. Token blocks live in ui.css under :root[data-gabara="..."]; data-theme stays
   light/dark for charts, contrast helpers and existing rules. */
const GabaraLooks = (function () {
  "use strict";
  const designs = Object.freeze(["eclipse","nineveh","kyoto"]);
  const names = Object.freeze(["dark","light",...designs]);
  const valid = key => names.includes(key);
  const base = key => (key === "light" || key === "kyoto") ? "light" : "dark";
  const isCustom = key => designs.includes(key);
  const themeName = key => key.charAt(0).toUpperCase()+key.slice(1);
  const descriptions = ["Turquoise iris", "Lapis and gold", "Ink and blossom"];
  const miniatures = new Map();
  // v3.2.0 fixes: per-scale pigment cache (the 1.65 mounted eye and the 0.55 thumbnail never
  // evict each other) and a per-host instance guard so a host cannot hold two live eyes.
  const pigmentCache = new Map();
  const instances = new WeakMap();
  let scene = null, sceneType = null;

  function choose(key) {
    const root = document.documentElement;
    root.setAttribute("data-theme",base(key));
    if(isCustom(key))root.setAttribute("data-gabara",key);
    else root.removeAttribute("data-gabara");
    if(key!==sceneType && scene){
      scene.remove();
      scene = null;
      sceneType = null;
    }
  }
  function choices(selected) {
    const themed = designs.map((key,i) =>
      '<button type="button" class="gz-choice" data-gz-choice="'+key+'" aria-pressed="'+(selected===key)+'" onclick="setThemeChoice(\''+key+'\')">'+
      '<span class="gz-thumb" aria-hidden="true" data-gz-mini="'+key+'"></span><span class="gz-copy"><b>'+themeName(key)+'</b><small>'+descriptions[i]+'</small></span>'+
      '<span class="gz-tick" aria-hidden="true"></span></button>').join("");
    const classic = ["dark","light"].map(key =>
      '<button type="button" class="gz-classic" data-gz-choice="'+key+'" aria-pressed="'+(selected===key)+'" onclick="setThemeChoice(\''+key+'\')">'+
      '<span class="gz-swatch" aria-hidden="true"></span>'+themeName(key)+'<span class="gz-tick" aria-hidden="true"></span></button>').join("");
    return '<fieldset class="gz-options"><legend>Theme</legend><div class="gz-options-grid">'+themed+'</div><div class="gz-classics">'+classic+'</div></fieldset>';
  }
  function canvasForArt(){
    const c=document.createElement("canvas");
    c.setAttribute("aria-hidden","true");
    return c;
  }
  function thumb(key){
    if(miniatures.has(key))return miniatures.get(key);
    const pic=canvasForArt(),small=canvasForArt();
    small.width=296;small.height=156;
    paint(pic,designs.indexOf(key),.6);
    const c=small.getContext("2d");
    if(key==="kyoto") c.drawImage(pic,0,-113,296,296);
    else c.drawImage(pic,-315,0,624,156);
    if(key==="eclipse"){
      const demo=canvasForArt();
      const draw=makeEye(demo,.55);
      draw.show(true,false);
      c.drawImage(demo,3,-5,290,166);
      draw.dispose();
    }
    miniatures.set(key,small);
    return small;
  }
  function thumbnails(container){
    for(const slot of container.querySelectorAll("[data-gz-mini]")){
      const key=slot.getAttribute("data-gz-mini");
      if(!isCustom(key)||slot.firstChild)continue;
      try { slot.appendChild(thumb(key)); } catch(e) {
        // The button label and swatch remain usable without canvas support.
        slot.setAttribute("data-fallback","true");
      }
    }
  }
  function decorate(container,key){
    if(!container)return;
    const host=container.querySelector(".hero-left");
    if(host && isCustom(key)){
      if(!scene || sceneType!==key){
        try{
          const artwork=canvasForArt();
          artwork.className="gz-scenery";
          paint(artwork,designs.indexOf(key),1.15);
          scene=artwork;sceneType=key;
        }catch(e){
          scene=null;sceneType=null;
        }
      }
      if(scene && scene.parentNode!==host)host.appendChild(scene);
    }
    thumbnails(container);
  }

  // Decoration only. The existing wallet state machine controls every transition.
  function mountEye(host){
    if(instances.has(host))return instances.get(host);
    const canvas=canvasForArt();
    canvas.className="gz-real-eye";
    const eye=makeEye(canvas);
    let last="unknown",gone=false;
    function setState(state,animate){
      if(gone)return;
      const wasKnown = last === "locked" || last === "unlocked";
      const known = state === "locked" || state === "unlocked";
      const canOpen = state === "unlocked" && !document.hidden;
      eye.show(canOpen,!!animate && known && wasKnown && !document.hidden && last !== state);
      last=document.hidden?"unknown":state;
    }
    function hide(){ if(document.hidden)setState("unknown",false); }
    host.appendChild(canvas);
    document.addEventListener("visibilitychange",hide);
    const api=Object.freeze({setState,destroy(){
      if(gone)return;
      gone=true;
      instances.delete(host);
      document.removeEventListener("visibilitychange",hide);
      eye.dispose();
      canvas.remove();
    }});
    instances.set(host,api);
    return api;
  }
 function makeEye(surface,s=1.65){
   const w=560,h=320,pi=Math.PI,twopi=2*pi;
   const cx=280,cy=158,range=213,radius=91;
   // v3.2.0 fix: pigment layers + lashes are cached per scale (a Map, not one slot, so the 0.55
   // thumbnail never evicts the 1.65 mounted eye). A remount reuses the procedural iris instead
   // of recomputing its ~4.7x pigment pixel loop and the 65,536-sample table.
   const cached=pigmentCache.get(s);
   const layer=cached?cached.layer:document.createElement("canvas");
   surface.width=Math.round(w*s);surface.height=Math.round(h*s);
   if(!cached){layer.width=surface.width;layer.height=surface.height;}
   const ctx=surface.getContext("2d");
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
   const lashes=cached?cached.lashes:[];
   if(!cached){
   const b=layer.getContext("2d");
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
   if(pigmentCache.size>=6)pigmentCache.delete(pigmentCache.keys().next().value);
   pigmentCache.set(s,{layer,lashes});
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
 function paint(canvas,index,scale){
  const W=index===2?560:1200,H=index===2?560:300;

  canvas.width=Math.round(W*scale);canvas.height=Math.round(H*scale);
  const c=canvas.getContext("2d");
  c.scale(scale,scale);
  let seed=731+index;
  const rand=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed/4294967296};
  const pi=Math.PI,tau=2*pi,cos=Math.cos,sin=Math.sin;
  function color(g,colors){colors.forEach((v,i)=>g.addColorStop(i/(colors.length-1),v));return g}
  const linear=(x1,y1,x2,y2,...colors)=>color(c.createLinearGradient(x1,y1,x2,y2),colors);
  const halo=(x,y,r,...colors)=>color(c.createRadialGradient(x,y,0,x,y,r),colors);
  const box=(x,y,w,h,col)=>{c.fillStyle=col;c.fillRect(x,y,w,h)};
  const disc=(x,y,r,col)=>{c.fillStyle=col;c.beginPath();c.arc(x,y,r,0,tau);c.fill()};
  function path(points,col,width){
    c.beginPath();c.moveTo(points[0],points[1]);
    for(let j=2;j<points.length;j+=2)c.lineTo(points[j],points[j+1]);
    if(width){c.strokeStyle=col;c.lineWidth=width;c.stroke()}else{c.fillStyle=col;c.closePath();c.fill()}
  }
  function oval(x,y,rx,ry,a,col){c.beginPath();c.ellipse(x,y,rx,ry,a,0,tau);c.fillStyle=col;c.fill()}
  function glow(x,y,rx,ry,rgb){
    c.save();c.translate(x,y);c.scale(rx,ry);disc(0,0,1,halo(0,0,1,rgb,rgb.slice(0,7)+"00"));c.restore()
  }
  function grain(amount){
   c.setTransform(1,0,0,1,0,0);const img=c.getImageData(0,0,canvas.width,canvas.height),buf=img.data;
   for(let k=0;k<buf.length;k+=4){let a=(rand()+rand()-1)*amount;buf[k]+=a;buf[k+1]+=a;buf[k+2]+=a}
   c.putImageData(img,0,0);
  }
  function stars(n,col){
   for(let i=0;i<n;i++){let x=rand()*W,y=rand()*H,r=Math.pow(rand(),5)*1+.2;
    c.globalAlpha=rand()*.72+.12;disc(x,y,r,col);
    if(r>1.16){path([x-r*3,y,x+r*3,y],col,.55);path([x,y-3*r,x,y+3*r],col,.55)}
   }
   c.globalAlpha=1;
  }
  function hills(base,a,b,col,rough=1){
   let pts=[0,H];let d=0;
   for(let j=0;j<=W+2;j+=1){d=(d+rand()-.49)*.93;
    pts.push(j,base+a*cos(j*.015+b)+a*.37*sin(j*.036+b*5)+a*.19*sin(j*.073+b*3)+d*rough)}
   pts.push(W,H);path(pts,col)
  }
  if(index===0){
   const x=876,y=150;
   box(0,0,W,H,linear(0,0,W,H,"#101e2b","#091422","#07101b","#081726"));
   box(0,0,W,H,halo(x,y,485,"#075263","#09293d","#07152400"));
   stars(690,"#aeebff");
   c.globalCompositeOperation="lighter";
   for(let i=0;i<190;i++){
     let xx=rand()*W;
     let yy=y+(xx-x)*-.2+25*sin(xx*.014)+(rand()-.5)*85;
     glow(xx,yy,40+rand()*120,4+rand()*44,i%3===0?"#11457713":"#07737008");
   }
   for(let i=0;i<220;i++){
     let a=rand()-.5;const pts=[];
     for(let q=100;q<1210;q+=6)pts.push(q,155+sin(q*.007+a*.93)*51+sin(q*.0019+a*4)*54+a*37);
     path(pts,i%4?"#00e1e507":"#22aaff09",.25+rand()*.42);
   }
   for(let i=0;i<3;i++){
     c.strokeStyle=["#5fffff55","#4fbccc3b","#5fffff27"][i];c.lineWidth=.8;
     c.beginPath();c.ellipse(x,y,202+128*i,110+i*23,-.27-i*.07,0,tau);c.stroke()
   }
   for(let k=0;k<14;k++){
     let a=k*.57,b=k%3;
     let xx=(202+128*b)*cos(a),yy=(110+b*23)*sin(a),d=-.27-b*.07;
     let px=x+xx*cos(d)-yy*sin(d),py=y+xx*sin(d)+yy*cos(d);
     glow(px,py,9,9,"#49f7ea9a");disc(px,py,k%3===0?2.2:1.5,"#c4fff4")
   }
   for(let k=0;k<80;k++){
     let a=rand()*tau, v=rand()*48;
     let xx=x+(243+v)*cos(a),yy=y+(108+v*.48)*sin(a)+sin(a*4)*4;
     const rad=rand()**3*1.35+.23;
     disc(xx,yy,rad,"#73d3da80");
     if(k%8===1)glow(xx,yy,9,9,"#2ad5f397");
   }
   glow(x,y,395,209,"#0a5f6322");
   c.globalCompositeOperation="source-over";
   box(0,0,744,H,linear(0,0,744,0,"#0a1724","#091421fb","#08141fca","#08141f00"));
   grain(5);
  }
  if(index===1){
   box(0,0,W,H,linear(0,0,0,300,"#061426","#0d2846","#17405b","#97604a","#df9e53","#13273a"));
   stars(460,"#ffe4a3");
   const sx=928,sy=146;
   glow(sx,sy,270,200,"#ffc356c9");
   for(let l=0;l<5;l++){
    c.strokeStyle=l===0?"#ffda82a4":"#ffda8255";c.lineWidth=l%3===0?1.15:.5;
    c.beginPath();c.arc(sx,sy,97+l*14,0,tau);c.stroke()
   }
   for(let l=0;l<120;l++){
    const a=l*pi/60,s=102+(l%5===0?8:3);
    path([sx+101*cos(a),sy+101*sin(a),sx+s*cos(a),sy+s*sin(a)],"#ffdc96",.7)
   }
   disc(sx,sy,87,linear(0,55,0,203,"#fff2be","#ffca69","#ef8731"));
   for(let l=0;l<100;l++){
    let xx=rand()*W,b=rand()*135+72;
    box(xx,b,rand()*178,rand()*1.6,"#ffe2a355")
   }
   hills(179,12,.5,"#aa6b4696");hills(187,13,.9,"#744b3caa");
   for(let i=0;i<385;i++){
     let u=rand()*W,v=165+rand()*48+sin(u*.03)*10;
     box(u,v,rand()*22+6,56,"#44353b");box(u,v,rand()*17+3,1,"#d18a51");
   }
   function wall(x,y,w,h,lit,top){
    box(x,y,w,h,linear(0,y,0,y+h,lit?"#9a5835":"#2b2b36",lit?"#a6653e":"#152431",lit?"#543d35":"#142333"));
    for(let d=0;d<w;d+=7){box(x+d,y-3,4,4,lit?"#b6733e":"#2a2a31");box(x+d,y-3,4,1,"#ffcf7a")}
    box(x,y,w,2.3,"#fac479");box(x,y+4,w,1,"#bf8046");box(x,y+h-3,w,1.3,"#dd9a4d");
    for(let d=3;d<w-4;d+=top?9:14){
      box(x+d,y+7,3,h-11,"#1321338e");box(x+d+3,y+7,1.2,h-11,"#fbbd6b86");
      if(rand()>.41)box(x+d+1,y+8,1.5,3.4,"#ffce6d");
    }
   }
   for(let j=0;j<4;j++){
     let w=294-j*66,xx=903-w/2,yy=198-j*27;
     wall(xx,yy,w,29,false,j>1);wall(xx+w,yy,63-j*13,29,true,j>1)
   }
   wall(867,88,72,31,false,true);wall(939,88,18,31,true,true);
   box(883,84,40,4,"#f2b251");box(885,81,36,3,"#3a3740");box(890,78,26,3,"#ca8741");
   box(895,94,16,25,"#130f18");box(899,99,8,20,"#ffb241");
   glow(902,109,15,23,"#fe9a3dab");
   path([890,119,916,119,955,228,849,228],"#112232");
   for(let y=120;y<228;y+=3.5){let w=(y-119)*.35+11;box(903-w,y,2*w,1.2,"#c68950")}
   path([890,119,849,228],"#dea55e",3);path([916,119,955,228],"#dea55e",3);
   wall(481,215,330,25,false);wall(989,215,240,25,false);
   for(let x of [671,766,1013,1110]){
    wall(x,190,41,53,false);wall(x+41,190,11,53,true);
    box(x+11,211,19,31,"#0e1b2a");disc(x+20,212,9,"#0e1b2a");
    for(let u of [x+5,x+35]){glow(u,204,11,13,"#ffc440c1");disc(u,204,1.7,"#ffe5a8")}
   }
   box(0,239,W,61,linear(0,239,0,300,"#6c6052","#214159","#0b2339","#0b1c2e"));
   for(let i=0;i<1500;i++){
     const x=rand()*W,y=239+rand()*63;
     box(x,y,rand()*37,rand()*1.5,Math.abs(x-893)<rand()*180?"#f3b45799":"#dfb37632")
   }
   function palm(x,y,h){
    const s=h/82;c.save();c.translate(x,y);c.scale(s,s);
    path([0,0,3,-22,1,-51,-4,-80],"#081728",5);
    for(let d of [-1,1]){
     for(let k=0;k<5;k++){
       const a=d*(k*.38+.17),b=44+rand()*23;
       for(let j=0;j<24;j++){
        let t=j/23,px=-4+sin(a)*b*t,py=-80-cos(a)*b*t+t*t*25;
        path([px,py,px+d*7*(1-t),py+13*(1-t)+2],"#091929",2.3);
        disc(px,py,1.8,"#091929");
       }
     }
    }c.restore();
   }
   palm(1112,263,107);palm(1168,264,148);palm(740,261,59);palm(691,259,81);palm(631,270,114);
   path([1200,223,1143,239,1101,242,1083,269,970,294,974,300,1200,300],"#091928");
   path([510,232,706,236,725,248,763,254,814,277,869,300,500,300],"#0c1b29");
   box(0,0,825,H,linear(0,0,825,0,"#0c1d32","#0c1d32","#0c1d32f7","#0c1d32bb","#0c1d3200"));
   for(let top of [10,H-10]){
    for(let i=0;i<W;i+=20){path([i,top,i+5,top-3.5,i+10,top,i+5,top+3.5,i,top],"#f4c66e73",.9);disc(i+15,top,1,"#efc48390")}
    box(0,top===10?17:H-17,W,1,"#e5bf785a")
   }
   grain(8)
  }
  if(index===2){
   box(0,0,W,H,linear(0,0,0,H,"#f7f2e9","#f5eee2","#f6e7d5","#d6c6b2"));
   const ink="#373339";
   disc(354,300,78,linear(0,222,0,387,"#b73237","#dc5947","#f58762"));
   for(let i=0;i<85;i++){
    const xx=rand()*W,yy=238+rand()*142;
    box(xx,yy,rand()*116,rand()*2,"#fcf4e45e")
   }
   hills(372,20,.5,"#b6a494",2);
   hills(377,16,1.4,"#c7b3a6",1.2);
   let summit=215;
   const slope=x=>300+Math.pow(Math.max(0,Math.abs(summit-x)-13),.82)*1.6+Math.sin((x-summit)/12)*2+Math.sin(x/8)*1.3;
   let ridge=[0,H];
   for(let x=0;x<=W;x+=2)ridge.push(x,slope(x)+rand()*3);
   ridge.push(W,H);path(ridge,linear(0,305,0,448,"#6f7175","#9c918d","#e5d7c5"));
   for(let i=0;i<400;i++){
    let x=summit-76+rand()*151,y=slope(x)+1;
    const l=rand()*Math.max(0,1-Math.abs(x-summit)/76)*41;
    const d=(x-summit)/45;
    path([x,y,x+4,y+2,x+d*l*.4,y+l*.6,x+d*l,y+l],"#fff8e7aa");
   }
   for(let i=0;i<150;i++){
    const x=rand()*W,y=351+rand()*107;oval(x,y,6+rand()*97,rand()*4,0,"#faf5e934")
   }
   hills(433,17,.4,"#858482",2.1);
   hills(449,15,.8,"#535659",1.9);
   function pine(x,y,h,col){
    path([x,y-h,x,y],col,Math.max(1,h*.034));
    for(let b=0;b<18;b++){
     let t=(b+1)/18,u=y-h+t*h*.88,v=(rand()*.07+.13)*h*t+.6;
     path([x,u-h*.12,x-v,u+3,x-v*.37,u,x,u+4,x+v,u+1],col)
    }
   }
   for(let j=0;j<235;j++){let x=rand()*W;pine(x,455+16*sin(x*.017),rand()*27+11,"#515459")}
   const px=394,py=339;
   box(px-1.1,py-35,2.2,55,ink);
   for(let j=0;j<7;j++)oval(px,py-21+j*3,j*.45+1.4,1.2,0,ink);
   for(let i=0;i<5;i++){
    let y=py+20*i,w=28+i*5;
    box(px-w*.54,y+7,w*1.08,25,ink);
    box(px-w*.47,y+15,w*.94,7,"#ab6550");
    for(let t=-3;t<4;t++)box(px+t*w*.14,y+14,2.2,9,"#3c3131");
    path([px-w,y+7,px-w*.79,y+8,px-w*.37,y+3,px-3,y-4,px+3,y-4,px+w*.37,y+3,px+w*.79,y+8,px+w,y+7,px+w*.85,y+12,px+w*.35,y+15,px-w*.35,y+15,px-w*.85,y+12],"#302e32");
    path([px-w*1.04,y+4,px-w*.81,y+11,px+w*.8,y+11,px+w*1.04,y+4],ink,1.8)
   }
   box(0,462,W,98,linear(0,462,0,560,"#e2cfc1","#aead9f","#7e7774"));
   for(let i=0;i<520;i++){box(rand()*W,462+rand()*99,rand()*71,rand()*1.2,"#f3e8d694")}
   path([560,389,507,414,461,421,427,439,378,436,339,447,289,461,267,470,207,474,560,487],"#353a3a");
   for(let j=0;j<66;j++){let x=440+rand()*129;pine(x,446-(x-440)*.34,rand()*76+11,"#373835")}
   for(let j=0;j<80;j++){let x=rand()*160;pine(x,550-x*.23,rand()*64+35,"#333337")}
   path([0,495,52,466,85,503,172,485,200,524,371,560,0,560],"#343238");
   for(let i=0;i<6;i++){
     let x=238+rand()*85,y=241+rand()*42,s=rand()*5+3;
     path([x-s,y-2,x-2,y-1,x,y+1,x+2,y-2,x+s,y-4],ink,1.2)
   }
   function twig(x,y,dx,dy,deep){
    let len=Math.hypot(dx,dy),endX=x+dx,endY=y+dy;
    let kneeX=x+dx*.59+rand()*7,kneeY=y+dy*.35+rand()*7;
    path([x,y,kneeX,kneeY,endX,endY],deep>=2?ink:"#6c4847",Math.max(.75,deep*deep*.45));
    if(deep===0){
      for(let b=0;b<10;b++){
       let px=endX+rand()*31-15,py=endY+rand()*26-13,s=rand()*4+1;
       let shade=["#d88683","#e8aba0","#fee3cb","#f3c9be","#ffebd9","#b9555b"][b%6];
       for(let j=0;j<5;j++){let a=j*tau/5;oval(px+s*cos(a),py+s*sin(a),s,.58*s,a,shade)}
       disc(px,py,s*.44,"#ae4c46")
      }
    }else{
     const a=Math.atan2(dy,dx);
     for(let k=-1;k<=1;k+=2){
       const theta=a+k*(rand()*.55+.15),l=len*(.55+rand()*.29);
       twig(endX,endY,l*cos(theta),l*sin(theta),deep-1)
     }
    }
   }
   twig(583,48,-57,61,4);twig(582,81,-53,-6,3);
   twig(-32,545,74,-42,3);
   for(let i=0;i<57;i++){
     let x=130+rand()*430,y=210+rand()*350;
     oval(x,y,1+rand()*3,.8+rand(),rand()*pi,"#f7b9adcc")
   }
   grain(14)
  }
 }
  return Object.freeze({valid,base,isCustom,choose,choices,decorate,thumbnails,mountEye,makeEye,paint});
})();

/* ================================================================================================
   Gabara Z0 Node — dashboard v7 (Phase 18, v2.2.0-rc1)
   A single-page local control panel. Bundled locally: no CDN, no external fonts, no analytics, no
   network requests besides the loopback dashboard API. State lives in S; views are pure render
   functions; a single poller refreshes /api/status (paused while the page is hidden).
   ================================================================================================ */

const $ = (id) => document.getElementById(id);
const ATOM = 1e8;
const CSRF = (document.querySelector('meta[name="csrf"]') || {}).content || "";

/* ------------------------------------------------------------------------------------------------
   1. Utilities
   ------------------------------------------------------------------------------------------------ */
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function esc(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}
function icon(name, cls) {
  return `<svg class="ic ${cls || ""}" aria-hidden="true"><use href="#i-${name}"></use></svg>`;
}
function num(v, def) {
  const n = Number(v);
  return Number.isFinite(n) ? n : def === undefined ? null : def;
}
/* WP2 C1: num() turns null/undefined into 0 (Number(null) === 0), which showed a missing age as
   "0s". numOrNull keeps "unknown" as null for numeric fields that may be absent. */
function numOrNull(v) {
  return typeof v === "number" && isFinite(v) ? v : null;
}
/* WP2 D1: the one synchronisation state vocabulary, a mirror of sync_state() in
   dashboard/src/main.rs and SyncPolicy.evaluate() in the Android app (the same 9 states and
   thresholds: 600 s tip age, 900 s height-progress stall). Rule order: low_storage_stop =>
   "paused" BEFORE !running => "offline" (the low-storage hold stops z0d; offline only when
   low_storage_stop is false). Used by the Overview Node Sync tile, the voting-only hero, the
   Node panel, the Storage phase, the wallet banner and the replay banner. Old payloads without
   node.sync_state are evaluated with the same rule. */
const SYNC_LABELS = { offline: "Stopped", replaying: "Replaying saved blocks", starting: "Starting…", paused: "Paused — low storage", no_peers: "Waiting for peers", stalled: "Stalled — no progress", unknown: "Sync state unknown", catching_up: "Catching up", synced: "Synchronized" };
function syncLabel(state, pct) {
  if (state === "replaying") return "Replaying saved blocks" + (pct != null && pct >= 0 && pct < 100 ? " — " + Math.round(pct) + "%" : "");
  return SYNC_LABELS[state] || SYNC_LABELS.unknown;
}
function syncTone(state) {
  return state === "synced" ? "" : state === "offline" ? "red" : "amber";
}
function syncEvaluate(i) {
  i = i || {};
  if (i.low_storage_stop === true) return "paused";
  if (i.running !== true) return "offline";
  if (i.replay_active === true) return "replaying";
  if (i.rpc_ok !== true || !(Number(i.height) > 0)) return "starting";
  const peersOut = Number.isFinite(i.peers_out) ? i.peers_out : null;
  if (peersOut != null && peersOut < 1) return "no_peers";
  // Mirrors Rust sync_state(): a non-finite tip_age or a non-boolean tip_stalled behaves like
  // missing stall data (unknown unless the stalled condition holds on a finite age).
  const tipAge = Number.isFinite(i.tip_age) ? i.tip_age : null;
  const tipStalled = typeof i.tip_stalled === "boolean" ? i.tip_stalled : null;
  const tipOld = tipStalled === true && tipAge != null && tipAge >= 0 && tipAge <= 600;
  if (i.progress_stalled === true || tipOld) return "stalled";
  if (peersOut == null || tipAge == null || tipStalled == null || tipAge < 0) return "unknown";
  if (tipStalled === false && tipAge <= 600 && peersOut >= 1) return "synced";
  return "catching_up";
}
function syncInputsOf(s) {
  const n = (s && s.node) || {};
  const peersOut = n.peers && typeof n.peers === "object" ? numOrNull(n.peers.outbound) : null;
  const tipAge = numOrNull(n.tip_age_secs) != null ? numOrNull(n.tip_age_secs) : numOrNull(n.tip_lane_age_secs); // lane age only for old payloads
  return {
    running: n.running === true,
    rpc_ok: n.rpc_ok === true,
    height: numOrNull(n.height) || 0,
    replay_active: !!(s && s.core_replay_active === true),
    low_storage_stop: !!(s && s.system && s.system.storage_est && s.system.storage_est.low_storage_stop),
    peers_out: peersOut,
    tip_age: tipAge,
    tip_stalled: typeof n.stalled === "boolean" ? n.stalled : null,
    progress_stalled: n.progress_stalled === true,
  };
}
function nodeSyncState(s) {
  const n = (s && s.node) || {};
  const st = n.sync_state;
  return (typeof st === "string" && SYNC_LABELS[st]) ? st : syncEvaluate(syncInputsOf(s));
}
/* WP2 C2 (D3, F043/F014/F030): keeper watchdog tri-state from the heartbeat (10 s freshness).
   true = running, false = NOT running, null/undefined = unknown (not reported) in grey — an
   unreported keeper is never rendered red and the Reliability keeper-down counter counts only
   keeper_alive === false. */
function keeperStateHtml(a) {
  return a === true ? `<span class="ok">running</span>` : a === false ? `<span class="bad">NOT running</span>` : `<span class="mut">unknown (not reported)</span>`;
}
function keeperTone(a) {
  return a === true ? "ok" : a === false ? "bad" : "mut";
}
function clamp(v, lo, hi) {
  return Math.max(lo, Math.min(hi, v));
}
function fmtZ0(atoms, dec, withUnit) {
  if (atoms == null || isNaN(atoms)) return "—";
  const d = dec == null ? 4 : dec;
  const v = Number(atoms) / ATOM;
  const s = v.toLocaleString(undefined, { minimumFractionDigits: d, maximumFractionDigits: d });
  return withUnit === false ? s : s + " Z0";
}
function fmtAmt(atoms, dec) {
  return fmtZ0(atoms, dec, false);
}
function parseZ0(s) {
  const v = parseFloat(String(s == null ? "" : s).replace(/,/g, ""));
  return Number.isFinite(v) ? Math.round(v * ATOM) : 0;
}
function fmtBytes(bytes) {
  if (bytes == null || isNaN(bytes)) return "—";
  let b = Number(bytes);
  if (b < 0) return "—";
  if (b < 1000) return Math.round(b) + " B";
  const units = ["KB", "MB", "GB", "TB"];
  let i = -1;
  do {
    b /= 1000;
    i++;
  } while (b >= 1000 && i < units.length - 1);
  const d = b >= 100 ? 0 : b >= 10 ? 1 : 2;
  return b.toFixed(d) + " " + units[i];
}
function fmtKb(kb) {
  return kb == null || isNaN(kb) ? "—" : fmtBytes(Number(kb) * 1024);
}
function fmtMiB(mb) {
  return mb == null || isNaN(mb) ? "—" : fmtBytes(Number(mb) * 1048576);
}
function fmtN(n) {
  if (n == null || n === "" || isNaN(n)) return "—";
  return Number(n).toLocaleString();
}
/* Hashrate reported by z0-miner is converted to MH/s by the backend (real miner output only).
   Small CPU rates read better in KH/s or H/s; nothing is ever shown when no value was parsed. */
function fmtHashrate(mh) {
  const v = num(mh);
  if (v == null || v < 0) return "—";
  if (v >= 0.1) return v.toFixed(2) + " MH/s";
  if (v >= 0.001) return (v * 1000).toFixed(v * 1000 >= 100 ? 1 : 2) + " KH/s";
  if (v > 0) return Math.round(v * 1e6).toLocaleString() + " H/s";
  return "0 H/s";
}
function fmtDur(secs) {
  if (secs == null || isNaN(secs)) return "—";
  let s = Math.floor(Number(secs));
  if (s < 0) return "—";
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  const x = s % 60;
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${String(m).padStart(2, "0")}m`;
  if (m > 0) return `${m}m ${String(x).padStart(2, "0")}s`;
  return `${x}s`;
}
function fmtCountdown(secs) {
  if (secs == null || isNaN(secs)) return "—";
  let s = Math.max(0, Math.floor(Number(secs)));
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${m}m`;
}
function fmtTime(t) {
  if (!t) return "—";
  try {
    return new Date(t * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  } catch (e) {
    return "—";
  }
}
function fmtDateTime(t) {
  if (!t) return "—";
  try {
    return new Date(t * 1000).toLocaleString([], { day: "2-digit", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
  } catch (e) {
    return "—";
  }
}
function fmtDay(t) {
  if (!t) return "—";
  try {
    return new Date(t * 1000).toLocaleDateString([], { day: "2-digit", month: "short", year: "numeric" });
  } catch (e) {
    return "—";
  }
}
function fmtAgo(t) {
  if (!t) return "—";
  const d = Math.max(0, Math.floor(Date.now() / 1000 - Number(t)));
  if (d < 10) return "just now";
  if (d < 60) return d + "s ago";
  if (d < 3600) return Math.floor(d / 60) + "m ago";
  if (d < 86400) return Math.floor(d / 3600) + "h ago";
  return Math.floor(d / 86400) + "d ago";
}
function pct(a, b) {
  return b > 0 ? clamp((a / b) * 100, 0, 100) : 0;
}
function shortAddr(a, head, tail) {
  a = String(a || "");
  const h = head == null ? 10 : head;
  const t = tail == null ? 8 : tail;
  if (a.length <= h + t + 1) return a;
  return a.slice(0, h) + "…" + a.slice(-t);
}
function shortHash(h, n) {
  h = String(h || "");
  const k = n == null ? 8 : n;
  if (h.length <= k * 2 + 1) return h;
  return h.slice(0, k) + "…" + h.slice(-k);
}
function estTime(height) {
  const n = S.status && S.status.node;
  if (!n || height == null) return null;
  const g = num(n.genesis_time);
  const b = num(n.block_target_seconds);
  if (g == null || b == null || b <= 0) return null;
  return g + Number(height) * b;
}
function fmtEstTime(height) {
  const t = estTime(height);
  return t == null ? "—" : "≈ " + fmtDateTime(t);
}
function estAgo(t) {
  return t ? fmtAgo(t) : "—";
}

/* ------------------------------------------------------------------------------------------------
   2. Preferences (cookie-backed: the Android WebView has DOM storage disabled)
   ------------------------------------------------------------------------------------------------ */
const S = {
  status: null,
  statusAt: 0,
  lastStatusRaw: "",
  connected: true,
  tab: "overview",
  sub: { staking: "overview", node: "node", system: "resources", settings: "wallet" },
  history: null,
  historyAt: 0,
  historyLoading: false,
  extra: {},
  // Open/closed state of <details> blocks, keyed by a stable name. The view is re-rendered on
  // every status tick, so without this an expanded raw-data/log block would collapse again on
  // the next render (a few seconds later) before it can be read.
  openDet: {},
  // Phase 21 performance profile (mirrored from /api/status.perf, saved via POST /api/perf).
  perf: { profile: "auto", poll_secs: null, reduce_anim: false, miner_max_workers: null },
  walletAt: 0,
  walletBusy: null,
  walletErr: null,
  // RC10.1: persistent wallet operation tracker (survives page navigation and browser refresh;
  // the authoritative state is the dashboard server's job table, restored on boot).
  op: null,
  opLastPoll: 0,
  opPolling: false,
  opWaiters: {},
  jobOverlay: null,
  submitGuard: false,
  bonds: null,
  bondsAt: 0,
  bondsLoading: false,
  bondsErr: null,
  node: { stake: null, stakeAt: 0, finality: null, finalityAt: 0, votekeys: null, votekeysAt: 0, loading: null },
  logs: { file: "z0d", q: "", level: "all", data: null, at: 0, loading: false, shown: 0 },
  addrBook: null,
  addrBookAt: 0,
  prefs: { theme: "dark", collapsed: false, alerts: { storage: true, offline: true, daemon: true } },
  forms: {},
  filters: { tx: "all", txq: "", txRange: "all" },
  charts: {},
  lastRender: { key: "", at: 0 },
  // WP3 F001: previous in-app locations for the Back bridge (window.z0Back).
  navStack: [],
  wizard: { step: 0, profile: "node-voter", mode: "full", open: false, dismissed: false, completed: false, wallet: "skip", walletCreated: false, svc: { node: true, miner: false } },
  // Phase 22: access token (fetched on demand, never stored), app-lock, app-update and
  // device permission state.
  sec: { token: null, bits: null, shown: false, busy: false },
  appLock: null,
  appUpdate: null,
  perm: null,
  reauthPending: false,
  alertsShown: {},
  freshUntil: 0,
  // Generation of the Stake Z0 dialog: bumped on open, close and every preview start so an
  // in-flight preview never writes into a dialog that was closed or reopened meanwhile.
  stakeGen: 0,
  // v3.2.0 vote-journal recovery: the Review dialog state (memory only) and the per-kind banner
  // dismissal (this session only — never persisted).
  vj: null,
  vjDismissed: {},
  // v3.2.0 additional scope: read-only live balance snapshot (/api/watch/status), automatic staking
  // (/api/autostake/status) and wallet notifications (/api/alerts/status). All optional endpoints:
  // absent/404 responses fall back to off/none so the dashboard works against older backends.
  watch: null,
  auto: null,
  alerts: null,
  storageForecast: null,
  autoModal: null,
};
const PREF_COOKIE = "z0ui";

function getCookie(name) {
  try {
    const parts = document.cookie ? document.cookie.split(";") : [];
    for (const p of parts) {
      const i = p.indexOf("=");
      if (i > 0 && p.slice(0, i).trim() === name) return decodeURIComponent(p.slice(i + 1).trim());
    }
  } catch (e) {}
  return "";
}
function setCookie(name, val) {
  try {
    document.cookie = name + "=" + encodeURIComponent(val) + "; path=/; max-age=31536000; SameSite=Strict";
  } catch (e) {}
}
function loadPrefs() {
  try {
    const raw = getCookie(PREF_COOKIE);
    if (!raw) return;
    const j = JSON.parse(raw);
    if (j && typeof j === "object") {
      if (GabaraLooks.valid(j.theme)) S.prefs.theme = j.theme;
      if (typeof j.collapsed === "boolean") S.prefs.collapsed = j.collapsed;
      if (j.alerts && typeof j.alerts === "object") Object.assign(S.prefs.alerts, j.alerts);
    }
  } catch (e) {}
}
function savePrefs() {
  try {
    setCookie(PREF_COOKIE, JSON.stringify(S.prefs));
  } catch (e) {}
}
function applyTheme() {
  // data-theme stays light/dark (base); custom themes add data-gabara="<theme>" and token blocks.
  const t = GabaraLooks.base(S.prefs.theme);
  GabaraLooks.choose(S.prefs.theme);
  const ic = $("themeIc");
  if (ic) ic.innerHTML = icon(t === "light" ? "moon" : "sun");
}
function toggleTheme() {
  // The top-bar button keeps alternating the base dark/light theme: from a custom theme it
  // switches to the opposite base (eclipse/nineveh -> light, kyoto -> dark).
  S.prefs.theme = GabaraLooks.base(S.prefs.theme) === "light" ? "dark" : "light";
  savePrefs();
  applyTheme();
  renderTopbar();
  if (S.tab === "settings" && (S.sub.settings || "wallet") === "appearance") {
    renderView(true);
  } else {
    paintCharts();
    syncWalletEye({ force: true });
  }
}
function toggleSidebar() {
  S.prefs.collapsed = !S.prefs.collapsed;
  savePrefs();
  $("app").classList.toggle("collapsed", !!S.prefs.collapsed);
  const t = $("sideToggle");
  if (t) t.setAttribute("aria-expanded", String(!S.prefs.collapsed));
}

/* ------------------------------------------------------------------------------------------------
   3. API layer
   ------------------------------------------------------------------------------------------------ */
function apiError(j, status) {
  if (j && j.error != null) {
    const e = typeof j.error === "string" ? j.error : j.error.message || JSON.stringify(j.error);
    const err = new Error(String(e));
    err.code = String(e);
    return err;
  }
  const err = new Error("Request failed (" + status + ")");
  err.code = "http_" + status;
  return err;
}
async function api(method, path, body) {
  const opt = { method, headers: {} };
  if (method !== "GET") {
    opt.headers["Content-Type"] = "application/json";
    opt.headers["X-Z0-CSRF"] = CSRF;
    opt.body = JSON.stringify(body == null ? {} : body);
  }
  let r;
  try {
    r = await fetch(path, opt);
  } catch (e) {
    S.connected = false;
    throw new Error("Cannot reach the dashboard service");
  }
  if (r.status === 401) {
    location.reload();
    throw new Error("Signed out — reloading");
  }
  let j = null;
  try {
    j = await r.json();
  } catch (e) {
    throw new Error("Unexpected response from the dashboard (" + r.status + ")");
  }
  if (r.status === 403) {
    throw apiError(j && j.error ? j : { error: "Security check failed — reload the page" }, 403);
  }
  if (!r.ok) throw apiError(j, r.status);
  if (j && j.error != null) throw apiError(j, r.status);
  return j;
}
const getJ = (path) => api("GET", path);
const postJ = (path, body) => api("POST", path, body);
async function walletRpc(method, params) {
  const r = await postJ("/api/wallet/rpc", { method, params: params || {} });
  return r.result;
}
async function nodeRpc(method, params) {
  const r = await postJ("/api/node/rpc", { method, params: params || {} });
  return r.result;
}

/* ------------------------------------------------------------------------------------------------
   4. Toasts, overlay, dialogs, fresh authentication
   ------------------------------------------------------------------------------------------------ */
function toast(msg, kind, ms) {
  const wrap = $("toasts");
  if (!wrap) return;
  while (wrap.children.length >= 4) wrap.removeChild(wrap.firstChild);
  const d = document.createElement("div");
  d.className = "toast " + (kind || "info");
  d.innerHTML = icon(kind === "ok" ? "check-circle" : kind === "bad" ? "alert" : "info") + `<span>${esc(msg)}</span>`;
  wrap.appendChild(d);
  setTimeout(() => {
    d.style.opacity = "0";
    d.style.transition = "opacity .2s";
    setTimeout(() => d.remove(), 220);
  }, ms || (kind === "bad" ? 5200 : 3400));
}

let overlayOnClose = null;
// rc11: what #overlay currently holds — "wizard" (the first-time setup), "dialog" (a modal such
// as a confirm/job dialog) or null. A dialog opened over the wizard never replaces it; when the
// dialog closes the wizard is restored at the same step with its entered choices intact.
let overlayKind = null;
// F038: true while the overlay on screen shows a one-time secret (recovery phrase, backup +
// recovery key, view key, voter key setup, pairing code). The Android app sets FLAG_SECURE
// while locked or while a sensitive overlay is shown, and releases it when the overlay closes.
let overlaySensitive = false;
function setSensitiveScreen(on) {
  try {
    if (nativeHas("setSensitiveScreen")) Z0Native.setSensitiveScreen(!!on);
  } catch (e) {}
}
function openOverlay(html, cls, sensitive) {
  const o = $("overlay");
  if (!o) return;
  overlayOnClose = null;
  overlayKind = "dialog";
  overlaySensitive = sensitive === true;
  setSensitiveScreen(overlaySensitive);
  o.innerHTML = `<div class="overlay" onclick="if(event.target===this)closeOverlay()"><div class="modal ${cls || ""}" role="dialog" aria-modal="true">${html}</div></div>`;
  document.documentElement.style.overflow = "hidden";
  const f = o.querySelector("input:not([type=hidden]):not([readonly]),textarea,select");
  if (f) {
    setTimeout(() => {
      try {
        f.focus();
      } catch (e) {}
    }, 40);
  }
}
function closeOverlay(keep) {
  S.stakeGen = (S.stakeGen || 0) + 1;
  overlaySensitive = false;
  setSensitiveScreen(false);
  const o = $("overlay");
  if (!o) return;
  if (!keep && typeof overlayOnClose === "function") {
    const fn = overlayOnClose;
    overlayOnClose = null;
    try {
      fn(false);
    } catch (e) {}
  }
  const wasDialog = overlayKind === "dialog";
  o.innerHTML = "";
  document.documentElement.style.overflow = "";
  overlayKind = null;
  // A confirm/job dialog opened from the setup wizard returned: restore the wizard in place.
  if (wasDialog && S.wizard.open) {
    setTimeout(() => {
      if (S.wizard.open && overlayKind === null) renderWizard();
    }, 0);
  }
}
function modalHead(title, ic, sub) {
  return `<div class="modal-h">${ic ? icon(ic, "lg") : ""}<h2>${esc(title)}</h2><button class="icon-btn" onclick="closeOverlay()" aria-label="Close">${icon("x")}</button></div>${sub ? `<div class="note" style="margin:-4px 0 12px">${sub}</div>` : ""}`;
}
function confirmDlg(o) {
  o = o || {};
  return new Promise((resolve) => {
    let done = false;
    const finish = (v) => {
      if (done) return;
      done = true;
      overlayOnClose = null;
      closeOverlay(true);
      resolve(v);
    };
    openOverlay(
      `${modalHead(o.title || "Confirm", o.icon || "alert")}<div class="modal-body">${o.body || ""}</div><div class="modal-foot"><button class="btn btn-ghost" onclick="window.__cf(false)">${esc(o.cancelText || "Cancel")}</button><button class="btn ${o.danger ? "btn-danger" : "btn-primary"}" id="cfYes" onclick="window.__cf(true)">${esc(o.confirmText || "Confirm")}</button></div>`,
      "narrow"
    );
    overlayOnClose = () => finish(false);
    window.__cf = finish;
  });
}
function reauth(reason) {
  return new Promise((resolve) => {
    let done = false;
    const finish = (ok) => {
      if (done) return;
      done = true;
      S.reauthPending = false;
      overlayOnClose = null;
      closeOverlay(true);
      resolve(ok);
    };
    const canDev = nativeHas("unsealPassphrase") && nativeSealed();
    openOverlay(
      `${modalHead("Confirm it's you", "shield", esc(reason || "Enter your wallet passphrase again to continue."))}
       <div class="modal-body">
         <div class="field"><label for="reauthPass">Wallet passphrase</label><input id="reauthPass" class="input" type="password" autocomplete="current-password" onkeydown="if(event.key==='Enter')window.__reauthGo()"></div>
         <div class="note" id="reauthErr" style="color:var(--red);min-height:18px;margin-top:8px"></div>
         <div class="note">${icon("info", "sm")} A confirmation lasts 2 minutes. It is checked against the unlocked session and never stored in plaintext.</div>
       </div>
       <div class="modal-foot">${canDev ? `<button class="btn btn-soft" onclick="window.__reauthDev()">${icon("shield-plain")}Use device lock</button>` : ""}<span class="sp"></span><button class="btn btn-ghost" onclick="window.__reauthDone(false)">Cancel</button><button class="btn btn-primary" id="reauthGo" onclick="window.__reauthGo()">${icon("check")}Confirm</button></div>`,
      "narrow"
    );
    overlayOnClose = () => finish(false);
    window.__reauthDone = finish;
    window.__reauthGo = async () => {
      const inp = $("reauthPass");
      const pass = inp ? inp.value : "";
      const btn = $("reauthGo");
      if (!pass) {
        $("reauthErr").textContent = "Enter the wallet passphrase.";
        return;
      }
      try {
        if (btn) btn.disabled = true;
        await postJ("/api/auth/fresh", { passphrase: pass });
        S.freshUntil = Date.now() / 1000 + 120;
        finish(true);
      } catch (e) {
        if (btn) btn.disabled = false;
        const el = $("reauthErr");
        if (el) el.textContent = e.message;
      }
    };
    window.__reauthDev = () => {
      if (!canDev) return;
      S.reauthPending = true;
      try {
        Z0Native.unsealPassphrase();
      } catch (e) {
        S.reauthPending = false;
      }
    };
    window.__reauthWithPass = async (pass) => {
      try {
        await postJ("/api/auth/fresh", { passphrase: pass });
        S.freshUntil = Date.now() / 1000 + 120;
        finish(true);
      } catch (e) {
        S.reauthPending = false;
        const el = $("reauthErr");
        if (el) el.textContent = e.message;
      }
    };
  });
}
async function withFresh(fn, reason) {
  try {
    return await fn();
  } catch (e) {
    if (/reauth required/i.test(e.message || "")) {
      const ok = await reauth(reason);
      if (!ok) throw new Error("Confirmation cancelled");
      return await fn();
    }
    throw e;
  }
}

/* clipboard / download / menus */
/* One-time sensitive output (recovery phrase, wallet backup, view key, voter pairing code):
   in the Android app it goes through Z0Native.copySensitive (EXTRA_IS_SENSITIVE on Android 13+,
   cleared after 45 s and when the app leaves the foreground). In a normal browser the general
   clipboard is used only after an armed two-click confirmation on the SAME button (the first
   click arms it for 8 s and warns; the second click copies), so the one-time output dialog is
   never replaced by a confirmation modal. */
let sensitiveCopyArm = null; // { text, until, btn, orig, timer }
function disarmSensitiveCopy() {
  const a = sensitiveCopyArm;
  if (!a) return;
  sensitiveCopyArm = null;
  try {
    clearTimeout(a.timer);
  } catch (e) {}
  try {
    if (a.btn && a.btn.isConnected !== false) a.btn.innerHTML = a.orig;
  } catch (e) {}
}
function copySensitiveText(text, label, btn) {
  const t = String(text == null ? "" : text);
  const lbl = label || "Z0 sensitive output";
  if (nativeHas("copySensitive")) {
    try {
      Z0Native.copySensitive(t, lbl);
      return;
    } catch (e) {
      toast("Secure copy failed", "bad");
      return;
    }
  }
  const b = btn && btn.tagName === "BUTTON" && btn.isConnected !== false ? btn : null;
  const now = Date.now();
  if (sensitiveCopyArm && sensitiveCopyArm.until > now && sensitiveCopyArm.text === t && (!b || sensitiveCopyArm.btn === b)) {
    disarmSensitiveCopy();
    copyText(t, "Copied to the general clipboard — clear it after pasting");
    return;
  }
  disarmSensitiveCopy();
  if (!b) {
    toast("Copy securely needs the dialog button — use Copy securely in the dialog", "bad");
    return;
  }
  const orig = b.innerHTML;
  b.textContent = "Click again to copy (general clipboard)";
  const timer = setTimeout(() => {
    if (sensitiveCopyArm && sensitiveCopyArm.btn === b) disarmSensitiveCopy();
  }, 8000);
  sensitiveCopyArm = { text: t, until: now + 8000, btn: b, orig, timer };
  toast("This copies sensitive output to the general system clipboard where other apps may read it. Click the button again within 8 seconds to copy. Clear it after pasting.", "info", 3600);
}
function copyText(t, okMsg) {
  t = String(t == null ? "" : t);
  const done = () => toast(okMsg || "Copied to clipboard", "ok", 1800);
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(t).then(done, () => fallbackCopy(t, okMsg));
  } else fallbackCopy(t, okMsg);
}
function fallbackCopy(t, okMsg) {
  try {
    const ta = document.createElement("textarea");
    ta.value = t;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
    toast(okMsg || "Copied to clipboard", "ok", 1800);
  } catch (e) {
    toast("Copy failed — select the text manually", "bad");
  }
}
function download(name, text) {
  try {
    const blob = new Blob([text], { type: "text/plain" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = name;
    document.body.appendChild(a);
    a.click();
    setTimeout(() => {
      URL.revokeObjectURL(a.href);
      a.remove();
    }, 1000);
  } catch (e) {
    toast("Download is not available here", "bad");
  }
}
function closeMenus() {
  document.querySelectorAll(".menu").forEach((m) => m.classList.add("hidden"));
}
function toggleMenu(ev, id) {
  if (ev) {
    ev.stopPropagation();
    ev.preventDefault();
  }
  const el = $(id);
  if (!el) return;
  const open = !el.classList.contains("hidden");
  closeMenus();
  if (!open) el.classList.remove("hidden");
}

/* ------------------------------------------------------------------------------------------------
   5. Native Android bridge (window.Z0Native; absent in a normal browser)
   ------------------------------------------------------------------------------------------------ */
function nativeHas(fn) {
  try {
    return !!(window.Z0Native && typeof Z0Native[fn] === "function");
  } catch (e) {
    return false;
  }
}
function nativeSealed() {
  try {
    return nativeHas("hasSealed") && Z0Native.hasSealed();
  } catch (e) {
    return false;
  }
}
/* R2 follow-up: sealed-passphrase format ("v1" | "v2" | ""); the bridge exposes only the tag. */
function nativeSealedFormat() {
  try {
    return (window.Z0Native && Z0Native.sealedFormat) ? String(Z0Native.sealedFormat() || "") : "";
  } catch (e) {
    return "";
  }
}
/* R2 follow-up: exact user-facing vault wording (kept verbatim for the docs and the selftest). */
const VAULT_LOCK_CHANGE_ORDER = "Changing the screen lock invalidates the saved passphrase: tap Unlock with device lock once (it reports the change and removes the unusable save) or Forget saved passphrase, then enter the passphrase and save it again — the wallet file is unaffected.";
const VAULT_V1_NOTE = "The saved passphrase was sealed by an older version without device-lock binding. It is upgraded to a device-lock-bound key the next time you unlock with the device lock (or save it again). Changing the screen lock does not invalidate the old save.";
const VAULT_V1_SAVE_AGAIN = "Your saved passphrase uses the older format without device-lock binding. Save it again to bind it to the device lock?";
/* Format-aware vault wording: v2 (or an unknown tag with a sealed file) keeps the current
   device-lock-bound text plus the exact lock-change recovery order; v1 never claims binding. */
function vaultSavedNoteHtml() {
  if (nativeSealedFormat() === "v1") return VAULT_V1_NOTE;
  return "A passphrase sealed by the Android Keystore (AES-256-GCM) is saved on this device. It is sealed by a Keystore key bound to the device lock: it can be unsealed only right after confirming the device lock in the app, and changing the screen lock invalidates the saved passphrase (enter the passphrase again and save it — the wallet file is unaffected). " + VAULT_LOCK_CHANGE_ORDER;
}
function vaultCardNoteHtml() {
  const base = "Optional: the wallet passphrase can be saved sealed by an Android Keystore key bound to the device lock (AES-256-GCM, hardware-backed where the device has a TEE), so you unlock the wallet (or confirm sensitive actions) by confirming the device screen lock (PIN, pattern, password or biometric) in the app instead of typing the passphrase. It is never stored in plaintext. Saving asks for the device lock once; afterwards the saved passphrase can be unsealed only right after confirming the device lock in the app (the Keystore key is usable for 30 seconds after that confirmation). Changing the screen lock invalidates the saved passphrase — enter the passphrase again and save it (the wallet file itself is not affected).";
  if (!nativeSealed()) return base;
  if (nativeSealedFormat() === "v1") return VAULT_V1_NOTE;
  return base + " " + VAULT_LOCK_CHANGE_ORDER;
}
function vaultSavedRowHtml() {
  if (!nativeSealed()) return `<span class="mut">none</span>`;
  if (nativeSealedFormat() === "v1") return `<span class="ok">saved (old format — not yet bound to the device lock)</span>`;
  return `<span class="ok">saved (sealed by the Android Keystore key bound to the device lock)</span>`;
}
function nativeDeviceSecure() {
  try {
    return nativeHas("deviceSecure") && Z0Native.deviceSecure();
  } catch (e) {
    return false;
  }
}
function nativeScanAvail() {
  return nativeHas("scanQr") && nativeHas("scannerAvailable") ? !!Z0Native.scannerAvailable() : nativeHas("scanQr");
}
window.z0NativeCb = function (op, ok, data) {
  if (op === "unseal") {
    if (ok && S.reauthPending) {
      S.reauthPending = false;
      if (window.__reauthWithPass) window.__reauthWithPass(data || "");
      return;
    }
    if (ok) {
      S.forms["wu.pass"] = data || "";
      doUnlock();
    } else {
      toast(data || "Device unlock failed", "bad");
    }
  } else if (op === "seal") {
    if (ok) toast("Passphrase saved — unlock with the device lock next time", "ok");
    else toast("Could not save the passphrase: " + (data || "error"), "bad");
    renderView(true);
  } else if (op === "forget") {
    toast("Saved passphrase removed", "ok");
    renderView(true);
  } else if (op === "scan") {
    if (ok) handleScan(data);
    else if (data && data !== "scan cancelled") toast(data, "bad");
  } else if (op === "token") {
    // "Forgot access token?" → device PIN/password/biometric confirmed, token returned once.
    if (ok && data) {
      S.sec.token = data;
      S.sec.bits = String(data).length * 4;
      S.sec.shown = true;
      toast("Access token recovered with your device lock", "ok");
      renderView(true);
    } else {
      toast(data || "Device lock was not confirmed", "bad");
    }
  } else if (op === "perm") {
    const p = fetchPermStatus();
    if (p) S.perm = p;
    if (data) toast(data, ok ? "ok" : "bad", 2600);
    rerenderLive(["access"]);
  } else if (op === "appUpdate") {
    const info = parseNativeJson(data) || {};
    const prev = S.appUpdateDl || {};
    // WP4 F140: the native result objects carry stage done/error (progress updates carry
    // stage "downloading"): only a finished download or a failure clears the busy flag, so the
    // Download button is enabled again after a failure (retry) or success (Download again).
    const busyNow = !(info.stage === "done" || info.stage === "error");
    S.appUpdateDl = Object.assign({ kind: "update" }, prev, info, { busy: busyNow });
    if (info.stage === "done") toast(info.msg || "Update downloaded and verified", "ok", 2600);
    else if (info.stage === "error") toast(info.msg || "Update download failed", "bad", 3600);
    renderView(false);
    if (S.wizard.open) renderWizardSafe();
  } else if (op === "appUpdateInstall") {
    toast(data || (ok ? "Android will ask you to confirm the update" : "Install could not start"), ok ? "ok" : "bad", 3600);
  } else if (op === "backup") {
    if (S.appUpdateDl && S.appUpdateDl.kind === "backup") {
      S.appUpdateDl = Object.assign({}, S.appUpdateDl, { msg: data || (ok ? "Backup saved" : "Backup failed") });
      const el = $("bkProg");
      if (el) el.textContent = S.appUpdateDl.msg;
    }
    toast(data || (ok ? "Backup saved" : "Backup failed"), ok ? "ok" : "bad", 3200);
  } else if (op === "backupImport") {
    if (S.appUpdateDl && S.appUpdateDl.kind === "restore") {
      S.appUpdateDl = Object.assign({}, S.appUpdateDl, { msg: data || (ok ? "Backup restored" : "Restore failed") });
      const el = $("brProg");
      if (el) el.textContent = S.appUpdateDl.msg;
    }
    toast(data || (ok ? "Backup restored" : "Restore failed"), ok ? "ok" : "bad", 4000);
    if (ok) {
      // The restored installation may now be waiting for activation: refresh the native
      // permission status and the wallet status so the restored-pending card appears.
      S.perm = fetchPermStatus();
      refreshStatus(true).then(() => renderView(true));
    }
  } else if (op === "clip") {
    toast(data || (ok ? "Copied" : "Copy failed"), ok ? "ok" : "bad", 3200);
  } else if (op === "restoreActivate") {
    if (ok) {
      try {
        closeOverlay();
      } catch (e) {}
      S.perm = fetchPermStatus();
      toast(data || "Signing enabled", "ok", 6000);
      refreshStatus(true).then(() => renderView(true));
    } else {
      // Re-enable the activation button (disabled on click to stop double taps).
      const b = document.getElementById("bkActivateGo");
      if (b) b.disabled = false;
      toast(data || "Activation failed", "bad", 4200);
    }
  }
};
function deviceUnseal() {
  if (!nativeHas("unsealPassphrase")) {
    toast("Device unlock is available only in the Android app", "bad");
    return;
  }
  S.forms["wu.pass"] = "";
  toast("Confirm the device screen lock…", "info", 2000);
  try {
    Z0Native.unsealPassphrase();
  } catch (e) {
    toast("Device unlock failed", "bad");
  }
}
function forgetSealed() {
  if (nativeHas("forgetPassphrase")) Z0Native.forgetPassphrase();
}
function clearSealedIfAny() {
  try {
    if (nativeSealed() && nativeHas("forgetPassphrase")) Z0Native.forgetPassphrase();
  } catch (e) {}
}
function scanTo(field) {
  if (!nativeScanAvail()) {
    toast("QR scanning is available only in the Android app", "bad");
    return;
  }
  try {
    Z0Native.scanQr(field || "sd.to");
  } catch (e) {
    toast("Scanner unavailable", "bad");
  }
}
function handleScan(text) {
  text = String(text || "").trim();
  if (!text) return;
  try {
    const ae = document.activeElement;
    if (ae && ae.blur) ae.blur();
  } catch (e) {}
  if (/^z0:/i.test(text)) {
    const rest = text.slice(3);
    const qi = rest.indexOf("?");
    const addr = qi >= 0 ? rest.slice(0, qi) : rest;
    const qs = qi >= 0 ? rest.slice(qi + 1) : "";
    S.forms["sd.to"] = addr;
    S.sendPreview = null;
    for (const kv of qs.split("&")) {
      const p = kv.split("=");
      if (p.length === 2 && p[0] === "amount" && !S.forms["sd.amount"]) {
        try {
          const a = decodeURIComponent(p[1]);
          if (/^\d+(\.\d{1,8})?$/.test(a)) S.forms["sd.amount"] = a;
        } catch (e) {}
      }
    }
  } else if (/[?&]/.test(text) && text.length > 200) {
    S.forms["sd.to"] = text.split("?")[0];
    S.sendPreview = null;
  } else {
    S.forms["sd.to"] = text;
    S.sendPreview = null;
  }
  toast("QR scanned — check the recipient address before sending", "ok");
  renderView(true);
  // the Send dialog may be open on top of the wallet view
  const sd = $("sd.to");
  if (sd) sd.value = S.forms["sd.to"] || "";
  const sa = $("sd.amount");
  if (sa && S.forms["sd.amount"]) sa.value = S.forms["sd.amount"];
}

/* ------------------------------------------------------------------------------------------------
   5b. Phase 22: dashboard access token, device-lock protection, app updates, device permissions
   ------------------------------------------------------------------------------------------------ */
function parseNativeJson(s) {
  try {
    return typeof s === "string" ? JSON.parse(s) : s;
  } catch (e) {
    return null;
  }
}
function fetchPermStatus() {
  if (!nativeHas("permissionStatus")) return null;
  try {
    return parseNativeJson(Z0Native.permissionStatus());
  } catch (e) {
    return null;
  }
}
function focusInOverlay() {
  try {
    const ae = document.activeElement;
    const o = $("overlay");
    return !!(ae && o && o.contains(ae) && /^(INPUT|TEXTAREA|SELECT)$/.test(ae.tagName));
  } catch (e) {
    return false;
  }
}
function renderWizardSafe() {
  if (S.wizard.open && !focusInOverlay()) renderWizard();
}
function rerenderLive(settingsSubs) {
  if (S.wizard.open) {
    // Only refresh the wizard when the overlay actually shows it (never over an open dialog).
    if (overlayKind === "wizard") renderWizardSafe();
    return;
  }
  const sub = S.sub.settings || "wallet";
  if (S.tab === "settings" && settingsSubs.indexOf(sub) >= 0) renderView(false);
  if (S.tab === "node" && (S.sub.node || "node") === "updates" && settingsSubs.indexOf("updates") >= 0) renderView(false);
}
async function ensureAccessData() {
  try {
    S.appLock = await getJ("/api/app-lock");
  } catch (e) {
    if (!S.appLock) S.appLock = { lock_on_screen_off: true };
  }
  const p = fetchPermStatus();
  if (p) S.perm = p;
  rerenderLive(["access"]);
}
/* WP4 F100: re-validate the verified update stored on disk (update.apk + update.apk.verified)
   after a page reload / app restart. When it is still the offered release's APK the Install
   button is re-enabled without downloading again; a stale file (different release/source,
   already installed, invalid) is discarded by the native side. Never installs anything.
   WP4 F100 review: the verified ~48 MB APK is discarded ONLY on authoritative evidence that
   the offered APK changed — a successful report (rep.ok !== false) whose apk.url / latest
   version differs from the stored manifest, or an explicit source change/clear (saveUpdateSource).
   A missing report (not checked yet) or a failed check (rep.ok === false, e.g. offline or
   rate-limited 12 h auto-check) proves nothing about the offered APK and keeps the verified
   download and its Install-ready state. */
function verifiedUpdateDl(pv) {
  return {
    kind: "update",
    busy: false,
    done: true,
    pct: 100,
    stage: "done",
    version_name: pv.version_name || "",
    version_code: pv.version_code || null,
    apk_url: pv.apk_url || "",
    sha_url: pv.sha_url || "",
    apk_name: pv.apk_name || "",
    msg: "Update " + (pv.version_name ? pv.version_name + " " : "") + "is downloaded and verified on this device — Install update can be used without downloading it again.",
  };
}
async function restoreVerifiedUpdateState() {
  if (!nativeHas("appUpdatePending")) return;
  const cur = S.appUpdateDl && S.appUpdateDl.kind === "update" ? S.appUpdateDl : null;
  if (cur && cur.busy) return;
  let p = null;
  try {
    p = parseNativeJson(Z0Native.appUpdatePending());
  } catch (e) {
    p = null;
  }
  if (!p || typeof p !== "object") return;
  const rep = S.appUpdate && S.appUpdate.report && typeof S.appUpdate.report === "object" ? S.appUpdate.report : null;
  const apk = rep && rep.apk && typeof rep.apk === "object" ? rep.apk : null;
  if (p.pending === true) {
    const repOk = !!rep && rep.ok !== false;
    const urlMatch = !!(repOk && apk && p.apk_url && apk.url && String(apk.url) === String(p.apk_url));
    const verMatch = !!(repOk && apk && !p.apk_url && p.version_name && rep.latest && String(rep.latest) === String(p.version_name));
    const urlMismatch = !!(repOk && apk && apk.url && p.apk_url && String(apk.url) !== String(p.apk_url));
    const verMismatch = !!(repOk && apk && !p.apk_url && p.version_name && rep.latest && String(rep.latest) !== String(p.version_name));
    if (urlMatch || verMatch) {
      S.appUpdateDl = verifiedUpdateDl(p);
    } else if (urlMismatch || verMismatch) {
      if (nativeHas("discardAppUpdate")) {
        try {
          Z0Native.discardAppUpdate();
        } catch (e) {}
        S.appUpdateDl = null;
      }
    } else if (!cur || !cur.done) {
      // No authoritative report yet (rep null, rep.ok === false or no apk asset): keep the
      // verified file and show the Install-ready state.
      S.appUpdateDl = verifiedUpdateDl(p);
    }
  } else if (cur && cur.done) {
    // The verified file is no longer stored (cancelled/failed install cleanup, source change).
    S.appUpdateDl = null;
  }
}
async function ensureAppUpdate() {
  try {
    S.appUpdate = await getJ("/api/app-update");
  } catch (e) {}
  await restoreVerifiedUpdateState();
  rerenderLive(["updates"]);
}
/* WP4 F144: after Android's install dialog closes (cancel/failure returns to the page) refresh
   the app-update state so the install outcome banner appears without a manual re-check. */
function refreshAppUpdateOnResume() {
  if (!nativeHas("installAppUpdate")) return;
  const onUpdates = (S.tab === "settings" && (S.sub.settings || "wallet") === "updates") || (S.tab === "node" && (S.sub.node || "node") === "updates");
  if (!onUpdates) return;
  ensureAppUpdate().catch(() => {});
}
if (typeof window !== "undefined" && window.addEventListener) window.addEventListener("focus", refreshAppUpdateOnResume);
if (typeof document !== "undefined" && document.addEventListener) document.addEventListener("visibilitychange", () => { if (!document.hidden) refreshAppUpdateOnResume(); });
function tokenStrengthLabel(bits) {
  const b = num(bits, num(S.status && S.status.auth_bits));
  if (b == null) return "—";
  return b >= 256 ? b + "-bit (256-bit secure)" : b + "-bit (legacy — regenerate to upgrade to 256-bit)";
}
async function loadAccessToken() {
  const r = await getJ("/api/auth/token");
  S.sec.token = r.token;
  S.sec.bits = r.bits;
  return r;
}
/* WP3 F012: the token block and the device-lock switch are rendered in Settings → Access &
   security and again in wizard step 4 (inside #overlay). Refresh whichever is on screen: the
   view behind and, when the wizard is open, the wizard itself (rerenderLive routes there). */
function refreshAccessSurfaces() {
  renderView(true);
  rerenderLive(["access"]);
}
async function toggleTokenShow() {
  if (S.sec.shown) {
    S.sec.shown = false;
    S.sec.token = null;
    refreshAccessSurfaces();
    return;
  }
  try {
    await loadAccessToken();
    S.sec.shown = true;
    refreshAccessSurfaces();
  } catch (e) {
    toast(e.message, "bad");
  }
}
async function copyAccessToken() {
  try {
    if (!S.sec.token) await loadAccessToken();
    copyText(S.sec.token, "Token copied");
  } catch (e) {
    toast(e.message, "bad");
  }
}
async function regenerateAccessToken() {
  const ok = await confirmDlg({
    title: "Regenerate access token",
    icon: "refresh",
    danger: true,
    confirmText: "Regenerate token",
    body: "A new random 256-bit access token replaces the current one.<br><br>• The old token stops working immediately.<br>• Every browser session is signed out (this device stays signed in).<br>• Wallet passphrases, funds, bonds and voter keys are not affected.<br><br>The new token can be shown here afterwards (Settings → Access &amp; security).",
  });
  if (!ok) return;
  try {
    const r = await postJ("/api/auth/regenerate", {});
    S.sec.token = null;
    S.sec.shown = false;
    S.sec.bits = r.token_bits || 256;
    toast("New " + (r.token_bits || 256) + "-bit token generated — old token and sessions invalidated", "ok", 2800);
    await refreshStatus(true);
    refreshAccessSurfaces();
  } catch (e) {
    toast(e.message, "bad");
  }
}
function recoverTokenWithDevice() {
  if (!nativeHas("recoverToken")) {
    toast("Device-lock recovery is available inside the Gabara Z0 Node app", "bad");
    return;
  }
  toast("Confirm your device screen lock…", "info", 2000);
  try {
    Z0Native.recoverToken();
  } catch (e) {
    toast("Device lock is not available", "bad");
  }
}
async function toggleAppLock() {
  // WP3 F012: the switch target is computed from the CURRENT state at click time, never from a
  // value captured in an older render, so it toggles both ways in the wizard and in Settings.
  const cur = S.appLock && S.appLock.lock_on_screen_off === false ? false : true;
  await saveAppLock(!cur);
}
async function saveAppLock(v) {
  try {
    S.appLock = await postJ("/api/app-lock", { lock_on_screen_off: !!v });
    toast("Device-lock protection " + (S.appLock.lock_on_screen_off ? "enabled" : "disabled"), "ok");
  } catch (e) {
    toast(e.message, "bad");
  }
  refreshAccessSurfaces();
}
function requestNotifications() {
  if (nativeHas("requestNotifications")) Z0Native.requestNotifications();
  else toast("Notifications are requested inside the Android app", "bad");
}
function requestBatteryExemption() {
  if (nativeHas("requestBatteryExemption")) Z0Native.requestBatteryExemption();
  else toast("Battery optimization settings are in the Android app", "bad");
}
function openSecuritySettings() {
  if (nativeHas("openSecuritySettings")) Z0Native.openSecuritySettings();
  else toast("Screen-lock settings are in the Android app", "bad");
}
function refreshPermSoon() {
  setTimeout(() => {
    const p = fetchPermStatus();
    if (p) S.perm = p;
    rerenderLive(["access"]);
  }, 300);
}
/* v3.2.0 Phase 2: the notification permission may have changed in Android settings while the
   app was in the background. Besides the access panel permission status, re-read
   /api/alerts/status so the Settings -> Alerts blocked banner (#alertsBlocked) reflects the
   permission the NodeService poller reports, and re-render the Alerts sub-tab when it is open. */
function refreshAlertsStatusSoon() {
  setTimeout(async () => {
    try {
      const al = await softGet("/api/alerts/status");
      if (al && typeof al === "object") {
        S.alerts = al;
        if (S.tab === "settings" && (S.sub.settings || "wallet") === "alerts") renderView(true);
      }
    } catch (e) {}
  }, 400);
}
window.z0PermRefresh = function () {
  refreshPermSoon();
  refreshAlertsStatusSoon();
};
/* WP2 C4 (F098): text for an update report whose versions could not be compared
   (update_available === null). Strips the updater's "could not compare versions: " prefix so the
   card and toast read as one sentence after "Cannot compare versions"; never "up to date". */
function appUpdateCompareMessage(rep) {
  const r = rep && typeof rep === "object" ? rep : {};
  const ve = typeof r.version_error === "string" ? r.version_error.trim() : "";
  const detail = ve.replace(/^could not compare versions:\s*/i, "").trim();
  const s = detail || "The release tag or the installed version could not be read as a version.";
  const cap = s.charAt(0).toUpperCase() + s.slice(1);
  return /[.!?]$/.test(cap) ? cap : cap + ".";
}
async function checkAppUpdate() {
  if (S.appUpdateBusy) return;
  S.appUpdateBusy = true;
  renderView(true);
  try {
    S.appUpdate = await postJ("/api/app-update/check", {});
    const rep = S.appUpdate && S.appUpdate.report;
    // WP4 F100: a fresh report may offer a different release — re-validate the stored verified
    // update against it (kept when it is the same APK, discarded when it is stale). A failed
    // check (rep.ok === false) is not evidence that the offered APK changed: the verified
    // download and its Install-ready state are kept (F100 review).
    if (!(rep && rep.ok === false)) {
      if (S.appUpdateDl && S.appUpdateDl.kind === "update" && S.appUpdateDl.done) S.appUpdateDl = null;
      await restoreVerifiedUpdateState();
    }
    if (rep && rep.ok === false) toast(rep.error || "Update check failed", "bad", 3200);
    else if (rep && rep.update_available === true) toast("Update available: " + (rep.latest || rep.tag || ""), "ok");
    else if (rep && rep.update_available === null) toast("Cannot compare versions: " + appUpdateCompareMessage(rep), "bad", 3600);
    else if (rep && rep.prerelease_only === true) toast("No stable update — pre-release " + (rep.latest || rep.tag || "") + " is not offered to stable installations", "info", 3600);
    else if (rep) toast("You already have the latest version", "ok");
  } catch (e) {
    toast(e.message, "bad", 3200);
  }
  S.appUpdateBusy = false;
  renderView(true);
}
async function saveUpdateSource() {
  const v = String(formOr("upd.src", "")).trim();
  const prevSource = S.appUpdate && S.appUpdate.source ? String(S.appUpdate.source) : "";
  const prevReport = S.appUpdate && S.appUpdate.report && typeof S.appUpdate.report === "object" ? S.appUpdate.report : null;
  try {
    S.appUpdate = await postJ("/api/app-update/source", { source: v });
    delete S.forms["upd.src"];
    // WP4 F100: a changed/cleared update source invalidates and removes a verified update
    // downloaded from the previous repository. Saving the UNCHANGED source must keep it
    // (F100 review): the server clears the stored report on every save, which is not evidence
    // that the offered APK changed, so the previous report is restored.
    const newSource = S.appUpdate && S.appUpdate.source ? String(S.appUpdate.source) : "";
    if (newSource !== prevSource) {
      if (S.appUpdateDl && S.appUpdateDl.kind === "update") S.appUpdateDl = null;
      if (nativeHas("discardAppUpdate")) {
        try {
          Z0Native.discardAppUpdate();
        } catch (e) {}
      }
    } else if (prevReport && (!S.appUpdate.report || typeof S.appUpdate.report !== "object")) {
      S.appUpdate.report = prevReport;
    }
    await restoreVerifiedUpdateState();
    toast(v ? "Update source saved" : "Update source cleared", "ok");
  } catch (e) {
    toast(e.message, "bad");
  }
  renderView(true);
}
async function toggleAutoUpdate() {
  const cur = !!(S.appUpdate && S.appUpdate.auto !== false);
  try {
    S.appUpdate = await postJ("/api/app-update/auto", { auto: !cur });
    toast("Automatic update checks " + (S.appUpdate.auto ? "enabled" : "disabled"), "ok");
  } catch (e) {
    toast(e.message, "bad");
  }
  renderView(true);
}
function downloadAppUpdate(apkUrl, shaUrl, apkName) {
  if (!nativeHas("downloadAppUpdate")) {
    toast("Downloading and installing the update is done inside the Gabara Z0 Node app", "bad", 3200);
    return;
  }
  S.appUpdateDl = { busy: true, pct: 0, msg: "Starting download…", done: false, error: null, canInstall: false };
  renderView(true);
  try {
    Z0Native.downloadAppUpdate(String(apkUrl || ""), String(shaUrl || ""), String(apkName || "update.apk"));
  } catch (e) {
    S.appUpdateDl = { busy: false, pct: 0, msg: "", done: false, error: "Download could not start", canInstall: false };
    renderView(true);
  }
}
function updateInstallBlockReason() {
  const wl = (S.status && S.status.wallet) || {};
  if (wl.busy_job == null && !(S.op && S.op.running)) return "";
  const nm = wl.busy_name ? " (" + String(wl.busy_name) + ")" : "";
  return "A wallet operation" + nm + " is in progress. Wait for it to finish before installing the update — installing restarts the app.";
}
/* WP4 F142: a running/starting staking daemon does NOT block an install (deliberate: the daemon
   cannot be resumed automatically after a restart without the passphrase), but the owner is
   told explicitly that automatic attestations stop and must be started again after unlocking. */
function updateDaemonNotice() {
  const wl = (S.status && S.status.wallet) || {};
  if (!(wl.daemon_running === true || wl.daemon_starting === true)) return "";
  const how = wl.daemon_starting === true && wl.daemon_running !== true ? "starting" : "running";
  return "Automatic attestations (the staking daemon) are " + how + ": installing stops automatic attestations, and they must be started again after unlocking the wallet.";
}
async function installAppUpdate() {
  if (!nativeHas("installAppUpdate")) return;
  const block = updateInstallBlockReason();
  if (block) {
    toast(block, "bad", 3600);
    return;
  }
  const dl = S.appUpdateDl && S.appUpdateDl.kind === "update" ? S.appUpdateDl : null;
  const rep = S.appUpdate && S.appUpdate.report;
  const ver = dl && dl.version_name ? dl.version_name : rep && rep.latest ? String(rep.latest) : "the update";
  const daemonNote = updateDaemonNotice();
  const ok = await confirmDlg({
    title: "Install update",
    icon: "download",
    body: `Install <b>${esc(String(ver))}</b>? Android will ask you to confirm and the app will restart. Your wallet, voter key and journal, chain data, settings and Storage Saver settings stay in place.${daemonNote ? " <b>" + esc(daemonNote) + "</b>" : ""}`,
    confirmText: "Install update",
    cancelText: "Cancel",
  });
  if (!ok) return;
  const block2 = updateInstallBlockReason();
  if (block2) {
    toast(block2, "bad", 3600);
    return;
  }
  try {
    Z0Native.installAppUpdate();
  } catch (e) {
    toast("Install could not start", "bad");
  }
}
/* Backup & migration (Settings → Backup & recovery / first-time setup) — in-app only. */
async function exportAppBackup() {
  if (!nativeHas("exportAppBackup")) {
    toast("Full app backups are available inside the Gabara Z0 Node app", "bad");
    return;
  }
  const pass = ($("bkPass") || {}).value || "";
  const prob = pass.length < 12 ? "Use a backup passphrase of at least 12 characters." : "";
  if (prob) {
    if ($("bkErr")) $("bkErr").textContent = prob;
    return;
  }
  if ($("bkErr")) $("bkErr").textContent = "";
  const ws = walletState();
  // Only a full-mode signing wallet needs the unlocked fresh passphrase window; voting-only and
  // external wallet files are not signing wallets (the dashboard cannot unlock them), and an
  // unknown mode with a wallet file fails closed as signing (mirrors BackupPolicy).
  const signing = ws.exists && ws.mode !== "external" && ws.mode !== "voting-only";
  if (signing && !ws.unlocked) {
    if ($("bkErr")) $("bkErr").textContent = "Unlock the wallet first, then confirm your wallet passphrase to export the full app backup.";
    return;
  }
  const freshLeft = num(ws.wl.fresh_secs_left, 0);
  if (ws.exists && ws.unlocked && freshLeft <= 1 && !(S.freshUntil && S.freshUntil > Date.now() / 1000)) {
    closeOverlay();
    const ok = await reauth("Confirm your wallet passphrase to export the app backup.");
    if (!ok) {
      toast("Passphrase confirmation cancelled — nothing was exported", "info");
      return;
    }
    await refreshStatus(false);
  } else closeOverlay();
  try {
    Z0Native.exportAppBackup(pass);
  } catch (e) {
    toast("Backup could not start", "bad");
  }
}
function importAppBackup() {
  if (!nativeHas("importAppBackup")) {
    toast("Restore is available inside the Gabara Z0 Node app", "bad");
    return;
  }
  const pass = ($("brPass") || {}).value || "";
  if (pass.length < 8) {
    if ($("brErr")) $("brErr").textContent = "Enter the backup passphrase (at least 8 characters).";
    return;
  }
  closeOverlay();
  try {
    Z0Native.importAppBackup(pass);
  } catch (e) {
    toast("Restore could not start", "bad");
  }
}
function openExportBackupModal() {
  openOverlay(
    `${modalHead("Export app backup", "download", "An encrypted backup of the essentials: wallet file and staking keystore, voter key and vote journal, staking state, settings and address book.")}
     <div class="modal-body">
       <div class="banner warn">${icon("shield")}<div class="bn-body"><b>The backup contains sensitive key material</b> (your voter private key, the encrypted wallet file, the staking keystore and staking state). It is encrypted with the passphrase below (PBKDF2 + AES-256-GCM). Store it somewhere safe.</div></div>
       <div class="banner info mt8">${icon("info")}<div class="bn-body">Android asks for your screen lock; when the wallet is unlocked you confirm your wallet passphrase too. After restoring on another device: stop all services on the old device and wipe/uninstall this app before activating signing there.</div></div>
       <div class="field mt12"><label for="bkPass">Backup passphrase (at least 12 characters — not stored, never sent anywhere)</label><input id="bkPass" class="input" type="password" autocomplete="new-password"></div>
       <div class="note" id="bkErr" style="color:var(--red);min-height:18px"></div>
       <div class="note">Not included: the dashboard/RPC tokens, the P2P identity, the LAN voter address (run/voter.addr), the device-lock setting and the blockchain database (~tens of GB, re-synced from peers; 60 GB or more of free internal storage recommended). Progress:</div>
       <div id="bkProg" class="note">${S.appUpdateDl && S.appUpdateDl.kind === "backup" ? esc(S.appUpdateDl.msg || "") : "Not started."}</div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><button class="btn btn-primary" onclick="exportAppBackup()">${icon("download")}Choose location &amp; export</button></div>`,
    "narrow"
  );
}
function openImportBackupModal() {
  openOverlay(
    `${modalHead("Restore app backup", "upload", "For a fresh installation (new device, or after moving from the test-signed build to the release-signed build).")}
     <div class="modal-body">
       <div class="banner warn">${icon("shield")}<div class="bn-body"><b>Signing stays locked after a restore.</b> The restored anti-double-sign journals and staking keystore are NOT activated: they are preserved under <code>run/previous-device/</code> (with this device's own journal) and signing stays locked until you confirm the previous device is retired in Settings → Backup &amp; recovery.</div></div>
       <div class="banner bad mt8">${icon("alert")}<div class="bn-body"><b>Never activate signing while the old device/installation still runs</b> — two signers with the same keys can lose funds or forfeit bonds. Stop the old device first and wipe/uninstall this app there (or reinstall on this same device).</div></div>
       <div class="rows tight mt8">
         ${krow("Restored live", "Wallet file, voter key, settings, address book")}
         ${krow("Kept aside (preserved, not active)", "Vote and staking journals, staking keystore — under <code>run/previous-device/</code>")}
         ${krow("Not transferred", "LAN voter address (run/voter.addr), device-lock settings, dashboard/RPC tokens and P2P identity — re-pair the wallet after moving devices")}
       </div>
       <div class="note mt8">After activation, run <b>Recover bonds</b> (Staking → My Bonds) to rebuild the staking keystore, then Start automatic attestations. The backup passphrase of older backups may be at least 8 characters.</div>
       <div class="field mt12"><label for="brPass">Backup passphrase (at least 8 characters)</label><input id="brPass" class="input" type="password" autocomplete="off"></div>
       <div class="note" id="brErr" style="color:var(--red);min-height:18px"></div>
       <div class="note">Status: <span id="brProg">${esc((S.appUpdateDl && S.appUpdateDl.kind === "restore" && S.appUpdateDl.msg) || "not started")}</span></div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><button class="btn btn-primary" onclick="importAppBackup()">${icon("upload")}Choose backup file &amp; restore</button></div>`,
    "narrow"
  );
}
function openActivateRestoreModal() {
  const p = S.perm && typeof S.perm === "object" ? S.perm : {};
  const prevDir = p.restore_previous_dir ? String(p.restore_previous_dir) : "run/previous-device/";
  openOverlay(
    `${modalHead("Enable signing after restore", "shield", "Confirm that the previous device or installation is retired.")}
     <div class="modal-body">
       <div class="banner bad">${icon("alert")}<div class="bn-body"><b>Only continue if the old device is stopped and this app's data there is wiped or uninstalled</b> (or this is the same device reinstalled). Two signers with the same keys can lose funds or forfeit bonds.</div></div>
       <div class="rows tight mt8">
         ${krow("Preserved previous-device archive", `<span class="mono tiny">${esc(prevDir)}</span>`)}
         ${krow("What happens", "Signing is unlocked on this device and fresh journals (vote journal, staking journal with a restore barrier) are created on the next start. The previous journals and staking keystore stay preserved — nothing is deleted.")}
         ${krow("After activation", "If a wallet was restored, run <b>Recover bonds</b> (Staking → My Bonds) to rebuild the staking keystore, then Start automatic attestations.")}
       </div>
       <div class="note mt8">Android asks for your screen lock before signing is enabled.</div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><button class="btn btn-primary" id="bkActivateGo" onclick="activateRestoredSigning()">${icon("shield")}Confirm the previous device is retired</button></div>`,
    "wide"
  );
}
function activateRestoredSigning() {
  if (!nativeHas("activateRestoredSigning")) {
    toast("Activation is available inside the Gabara Z0 Node app", "bad");
    return;
  }
  // Disable immediately: a second tap while the device-credential prompt is open would queue a
  // second prompt (the native side also ignores re-entry). Re-enabled on failure below.
  const b = document.getElementById("bkActivateGo");
  if (b) b.disabled = true;
  try {
    Z0Native.activateRestoredSigning();
  } catch (e) {
    if (b) b.disabled = false;
    toast("Activation could not start", "bad");
  }
}

/* ------------------------------------------------------------------------------------------------
   5c. v3.2.0 vote-journal recovery: guided banner, redacted details and review modal.
   Detection uses the typed status only (wallet.vote_journal.recoverable on the wallet screen,
   voter.vote_journal.recoverable on Staking & Voting). Error and log text is never inspected.
   Nothing here touches any journal file; the native helper owns the write.
   ------------------------------------------------------------------------------------------------ */
const VJ_COPY = {
  title: "Automatic attestations stopped",
  body: "This wallet's voting history belongs to another device. Confirm the previous signer has stopped before reviewing recovery.",
  review: "Review recovery",
  details: "View redacted details",
  cancel: "Cancel",
  recover: "Recover voting history",
  checkbox: "The previous signer has stopped and automatic restart mechanisms are retired (I closed its wallet/daemon and disabled any automatic restart — autostart, service, scheduled task or auto-launch — on that device; closing its window only is not enough).",
  recovered: "Recovered. Start automatic attestations from Staking & Voting when ready.",
  lockedNote: "Starting automatic attestations locks spending and blocks sends while restricted attestation continues",
  noReward: "Epochs without an attestation or vote earn nothing. No reward is promised.",
  redactedFooter: "The full diary, file names and hashes are not shown here; the redacted daemon log is under Staking & Voting → Advanced.",
};
const VJ_SIGN_REASON_LABELS = {
  wallet_locked: "wallet locked",
  wallet_not_full: "wallet mode is not full",
  restore_pending: "restore pending",
  update_pending: "update pending",
  busy_job: "wallet operation running",
  daemon_starting: "staking daemon starting",
  daemon_running: "staking daemon running",
  journal_host_mismatch_wallet: "wallet voting history belongs to another device",
  journal_host_mismatch_voter: "voter voting history belongs to another device",
  journal_not_verified: "voting history not verified",
  node_not_synced: "node not synced",
  node_offline: "node offline",
  wallet_sync_stale: "wallet scan stale",
  keystore_missing: "staking keystore missing",
  archive_pre_existing: "a different preserved archive exists",
  backup_not_current: "backup not current",
  recovery_running: "recovery in progress",
};
/* Short, safe per-code wording and the next safe action. The helper's raw message (which may
   carry paths or file names) is never shown; nothing here suggests manual file work. */
const VJ_BLOCKED = {
  not_host_mismatch: ["The voting history does not show a confirmed device mismatch.", "Refresh the status, then open Review recovery again."],
  missing: ["The voting history file is missing.", "Check that this is the right wallet and device — nothing was changed."],
  damaged: ["The voting history file appears damaged.", "Keep the device as it is and seek help before trying again — nothing was changed."],
  wrong_format: ["The voting history file has an unsupported format.", "Keep the device as it is and seek help — nothing was changed."],
  wrong_chain: ["The voting history belongs to a different chain.", "Check that this wallet and node are on the same network, then retry."],
  inconsistent_history: ["The voting history contains conflicting records.", "Keep the device as it is and seek help — nothing was changed."],
  untagged_history: ["The voting history contains older records that cannot be verified.", "Keep the device as it is and seek help — nothing was changed."],
  target_below_floor: ["The voting history would lower the recorded finality floor.", "Nothing was changed. Seek help before trying again."],
  identity_unavailable: ["The staking keys needed to verify this voting history are not available on this device.", "Run Recover bonds (Staking → My Bonds) first, then retry."],
  identity_mismatch: ["The voting history does not match this wallet's keys.", "Check that this is the right wallet and device — nothing was changed."],
  stale_history: ["This device's copy of the voting history is older than what the network has already counted.", "Keep the device as it is and seek help — nothing was changed."],
  pre_existing_archive: ["A different preserved copy already exists.", "Nothing was changed. Seek help before trying again."],
  writer_locked: ["Another process is still using the voting history.", "Wait for it to stop, then retry."],
  writer_running: ["A recovery is already running.", "Wait for it to finish, then refresh the status."],
  recovery_running: ["A recovery is already running.", "Wait for it to finish, then refresh the status."],
  state_changed: ["The voting history changed while you were reviewing it.", "Close and open Review recovery again to review the current state."],
  confirmation_required: ["The confirmation that the previous signer has stopped is required.", "Tick the confirmation box, then retry."],
  wallet_upgrade_required: ["This wallet needs an app update before recovery.", "Update the app, then retry."],
  node_unavailable: ["The node is not answering.", "Wait for the node to start, then retry."],
  chain_mismatch: ["The node is on a different chain than this wallet.", "Check the node network settings, then retry."],
  node_not_synced: ["The node is not synced yet.", "Wait for the node to finish syncing, then retry."],
  backup_not_current: ["The current backup is missing or out of date.", "Tap Export app backup on the Review recovery screen, then retry."],
  backup_missing: ["The current backup is missing.", "Tap Export app backup on the Review recovery screen, then retry."],
  backup_manifest_missing: ["The current backup has no verified manifest for this journal.", "Tap Export app backup on the Review recovery screen, then retry."],
  no_space: ["There is not enough free storage for recovery.", "Free some storage, then retry."],
  io: ["Recovery stopped because of a storage error.", "Check free storage, then retry. The original voting history is never deleted."],
};
function vjSafeCode(c) {
  const t = String(c == null ? "" : c).toLowerCase().replace(/[^a-z0-9_]+/g, "_").replace(/^_+|_+$/g, "").slice(0, 48);
  return t || "unknown";
}
/* Redaction helper for free-text probe fields (the reason): never emits a 64-hex token or any
   path-like token. All other redacted details are fixed labels or numbers. */
function vjSafeText(s) {
  let t = String(s == null ? "" : s);
  t = t.replace(/[0-9a-fA-F]{64}/g, "[redacted]");
  t = t.replace(/[^\s]*[\/\\][^\s]*/g, "[redacted]");
  return t.replace(/\s+/g, " ").trim();
}
function vjProbe(kind) {
  const s = S.status || {};
  const block = kind === "voter" ? s.voter : s.wallet;
  const vj = block && typeof block === "object" ? block.vote_journal : null;
  return vj && typeof vj === "object" ? vj : null;
}
function vjRecoverable(kind) {
  const vj = vjProbe(kind);
  return !!(vj && vj.recoverable === true);
}
function vjInProgress(kind) {
  const vj = vjProbe(kind);
  if (!vj) return false;
  return vj.recoverable === true || vj.recovery_phase === "reviewable" || vj.recovery_phase === "in_progress";
}
function vjActive(kind) {
  const vj = vjProbe(kind);
  return !!(vj && (vj.recoverable === true || vj.recovery_phase === "done"));
}
function vjBalanceCached(ws) {
  const wl = (ws && ws.wl) || {};
  if (vjInProgress("wallet")) return true;
  if (wl.recovery_at != null && wl.balance_fresh_after_recovery === false) return true;
  return false;
}
function vjDismiss(kind) {
  if (kind !== "wallet" && kind !== "voter") return;
  S.vjDismissed = S.vjDismissed || {};
  S.vjDismissed[kind] = true;
  renderView(true);
}
function vjStatusLabel(status) {
  switch (status) {
    case "ok": return "Matches this device";
    case "host_mismatch": return "Written on a different device/installation";
    case "unbound": return "Not bound yet";
    case "host_unverifiable": return "Cannot check";
    case "missing": return "Missing";
    case "damaged": return "Damaged";
    case "wrong_format": return "Wrong format";
    case "wrong_chain": return "Wrong chain";
    case "too_large": return "Too large";
    case "unreadable": return "Unreadable";
    case "unavailable": return "Not available";
    case "inconsistent": return "Conflicting records";
    default: return vjSafeText(status) || "Unknown";
  }
}
function vjHostStateLabel(h) {
  switch (h) {
    case "matches": return "matches this device";
    case "differs": return "different device/installation";
    case "unbound": return "not bound";
    case "here_unavailable": return "this device's binding unavailable";
    case "invalid": return "invalid";
    case null:
    case undefined:
    case "": return "not checked";
    default: return vjSafeCode(h);
  }
}
function vjAsideLabel(a) {
  switch (a) {
    case "absent": return "absent";
    case "ok": return "ok";
    case "damaged": return "damaged";
    case "wrong_format": return "wrong format";
    case "wrong_chain": return "wrong chain";
    case "too_large": return "too large";
    case "unreadable": return "unreadable";
    default: return vjSafeCode(a);
  }
}
function vjConsistencyLabel(status) {
  switch (status) {
    case "ok":
    case "host_mismatch": return "consistent";
    case "damaged":
    case "wrong_format":
    case "unreadable":
    case "too_large": return "damaged";
    case "wrong_chain": return "wrong chain";
    case "missing": return "missing";
    case "unbound": return "not bound";
    case "host_unverifiable": return "cannot check";
    default: return "unknown";
  }
}
function vjPhaseLabel(vj) {
  const phase = vj.recovery_phase;
  if (!phase) return "not started";
  if (phase === "reviewable") return "needs review";
  if (phase === "in_progress") return "in progress";
  if (phase === "done") return "completed" + (vj.recovery_at != null ? " at " + fmtDateTime(vj.recovery_at) : "");
  if (phase === "blocked") return "blocked";
  return vjSafeCode(phase);
}
function vjPhaseShort(vj) {
  if (!vj || typeof vj !== "object") return "—";
  if (vj.recoverable === true) return "needs review — belongs to another device";
  switch (vj.recovery_phase) {
    case "done": return "recovered" + (vj.recovery_at != null ? " at " + fmtDateTime(vj.recovery_at) : "");
    case "in_progress": return "recovery in progress";
    case "reviewable": return "needs review";
    case "blocked": return "blocked";
    default: return vj.status === "ok" ? "ok" : vjStatusLabel(vj.status);
  }
}
function vjBackupInfo(kind) {
  const b = S.status && S.status.backup;
  const last = b && typeof b === "object" ? b.last : null;
  if (!last || typeof last !== "object") return { has: false, match: null, at: null };
  const m = last.manifest_journal_match && typeof last.manifest_journal_match === "object" ? last.manifest_journal_match[kind] : null;
  return { has: true, match: m === true ? true : m === false ? false : null, at: numOrNull(last.at) };
}
function vjBackupSummary(kind) {
  const b = vjBackupInfo(kind);
  if (!b.has) return "none recorded yet";
  const m = b.match === true ? "matches this journal (verified current)" : b.match === false ? "not current" : "not recorded in the manifest";
  return (b.at != null ? fmtDateTime(b.at) + " · " : "") + "this journal: " + m;
}
/* Redacted details: whitelisted probe fields only (no digest, path, key, raw log or error text). */
function vjRedactedRows(kind) {
  const vj = vjProbe(kind) || {};
  const a = vj.aside && typeof vj.aside === "object" ? vj.aside : {};
  const status = typeof vj.status === "string" ? vj.status : "unavailable";
  const numTxt = (v) => (typeof v === "number" && isFinite(v) ? String(v) : "—");
  const rows = [];
  rows.push(["Journal", kind === "voter" ? "finality voter journal (votes)" : "wallet vote journal (z0-wallet.votes)"]);
  rows.push(["Status", vjStatusLabel(status) + " (" + vjSafeCode(status) + ")"]);
  rows.push(["Confirmed", vj.confirmed === true ? "yes" : "no"]);
  rows.push(["Reason", vjSafeText(vj.reason) || "—"]);
  rows.push(["This device's binding", vjHostStateLabel(vj.host_state)]);
  rows.push(["Chain", vj.chain_matches === true ? "matches this wallet's chain" : vj.chain_matches === false ? "does not match" : "not checked"]);
  rows.push(["Records", numTxt(vj.records) + " (bond-tagged: " + numTxt(vj.bond_tagged) + ", untagged: " + numTxt(vj.untagged) + ")"]);
  rows.push(["Finality floor", typeof vj.floor === "number" && isFinite(vj.floor) ? "slot " + vj.floor : "not recorded"]);
  rows.push(["History consistency", vjConsistencyLabel(status)]);
  rows.push(["Writer", vj.writer_locked === true ? "another writer is using the journal" : "stopped"]);
  rows.push(["Preserved archive", a.present === true ? "a preserved archive exists (" + vjAsideLabel(a.status) + (a.identical_to_live === true ? ", identical" : a.identical_to_live === false ? ", different" : "") + ")" : "no preserved archive yet"]);
  rows.push(["Archive status", vjAsideLabel(a.status)]);
  rows.push(["Archive host binding", vjHostStateLabel(a.host_state)]);
  rows.push(["Archive records", numTxt(a.records)]);
  rows.push(["Archive floor", typeof a.floor === "number" && isFinite(a.floor) ? "slot " + a.floor : "—"]);
  rows.push(["Recovery", vjPhaseLabel(vj)]);
  rows.push(["Last app backup", vjBackupSummary(kind)]);
  return rows;
}
function vjFinishModal() {
  const o = $("overlay");
  const md = o && o.querySelector(".modal");
  if (!md) return;
  const h2 = md.querySelector(".modal-h h2");
  if (h2) {
    h2.id = "vjModalTitle";
    md.setAttribute("aria-labelledby", h2.id);
  }
  md.setAttribute("tabindex", "-1");
  setTimeout(() => {
    try {
      const md2 = document.querySelector("#overlay .modal");
      if (!md2) return;
      const inp = md2.querySelector("input:not([type=hidden]):not([disabled]),textarea:not([disabled]),select:not([disabled])");
      if (inp && !md2.contains(document.activeElement)) inp.focus();
      else if (!md2.contains(document.activeElement)) md2.focus();
    } catch (e) {}
  }, 35);
}
function vjOpenDetails(kind) {
  kind = kind === "voter" ? "voter" : "wallet";
  const rows = vjRedactedRows(kind);
  const html = `${modalHead(VJ_COPY.details, "shield", (kind === "voter" ? "Finality voter voting history" : "Wallet voting history") + " — only safe summary fields are listed.")}
    <div class="modal-body vj-details">
      <div class="rows tight vj-detail-rows">${rows.map(([k, v]) => krow(esc(k), esc(v))).join("")}</div>
      <div class="note mt12">${esc(VJ_COPY.redactedFooter)}</div>
    </div>
    <div class="modal-foot"><button type="button" class="btn btn-primary" onclick="closeOverlay()">Close</button></div>`;
  openOverlay(html, "wide vj-modal");
  vjFinishModal();
}
function vjBannerHtml(kind) {
  if (!vjRecoverable(kind)) return "";
  if (S.vjDismissed && S.vjDismissed[kind]) return "";
  const id = kind === "voter" ? "vjBannerVoter" : "vjBannerWallet";
  const also = kind === "voter" && vjRecoverable("wallet") ? `<div class="note mt8 vj-also">Also: the finality voter's history belongs to another device.</div>` : "";
  return `<div class="banner bad vj-banner" id="${id}" data-vj-kind="${kind}" role="alert" aria-labelledby="${id}Title">${icon("alert")}<div class="bn-body"><b id="${id}Title">${esc(VJ_COPY.title)}</b><div class="vj-banner-body">${esc(VJ_COPY.body)}</div>${also}<div class="rowf mt8 vj-actions"><button type="button" class="btn btn-primary" onclick="vjOpenReview('${kind}')">${esc(VJ_COPY.review)}</button><button type="button" class="btn btn-ghost" onclick="vjOpenDetails('${kind}')">${esc(VJ_COPY.details)}</button><button type="button" class="btn btn-ghost" onclick="vjDismiss('${kind}')">${esc(VJ_COPY.cancel)}</button></div></div></div>`;
}
function vjBannerBlock(kind) {
  const b = vjBannerHtml(kind);
  return b ? `<div class="mb12 vj-banner-wrap">${b}</div>` : "";
}
function vjSignReasonLabel(r) {
  return VJ_SIGN_REASON_LABELS[r] || vjSafeCode(r);
}
function vjSignEligibility() {
  const se = S.status && S.status.signing_eligibility;
  if (!se || typeof se !== "object") return null;
  const reasons = Array.isArray(se.reasons) ? se.reasons.map((r) => vjSignReasonLabel(r)) : [];
  return { eligible: se.eligible === true, reasons };
}
function vjDaemonHealth(s) {
  const wl = (s && s.wallet) || {};
  const dp = wl.daemon_progress && typeof wl.daemon_progress === "object" ? wl.daemon_progress : {};
  const epoch = S.node && S.node.stake && S.node.stake.epoch != null ? S.node.stake.epoch : s && s.node && s.node.epoch != null ? s.node.epoch : null;
  if (wl.daemon_starting === true) return { tone: "warn", text: "starting" };
  if (wl.daemon_running !== true) return { tone: "mut", text: "stopped" };
  const lastEp = numOrNull(dp.last_attested_epoch);
  if (lastEp != null && epoch != null && lastEp === epoch) return { tone: "ok", text: "attested this epoch (" + lastEp + ")" };
  if (dp.registration_pending === true) return { tone: "warn", text: "running — registration pending — the new installation can vote from the next registration window" };
  if (lastEp != null) return { tone: "warn", text: "running — last attested epoch " + lastEp + (epoch != null ? " (current epoch " + epoch + ") — not yet attested this epoch" : "") };
  return { tone: "warn", text: "running — no attestation recorded this epoch yet" };
}
function vjHealthPairs(kind) {
  const s = S.status || {};
  const wl = s.wallet || {};
  const v = s.voter || {};
  const ws = walletState();
  const se = vjSignEligibility();
  const dh = vjDaemonHealth(s);
  const bonds = S.bonds;
  const activeN = bonds && Array.isArray(bonds.list) ? bonds.list.filter((b) => b.status === "active").length : null;
  const bondTxt = bonds ? activeN + " active / " + bonds.count + " total · " + fmtZ0(bonds.active, 2) : ws.unlocked ? "not loaded yet" : "not loaded — unlock to load";
  const spendTxt = ws.stakingLocked ? "locked — restricted attestations running" : ws.unlocked ? "unlocked — sending allowed" : "locked";
  const ns = nodeSyncState(s);
  const nodeTxt = ns === "synced" ? "synced · height " + fmtN(s.node && s.node.height) : syncLabel(ns);
  const vjV = v.vote_journal && typeof v.vote_journal === "object" ? v.vote_journal : null;
  const voterTxt = (v.running ? "running" : "stopped") + (vjV ? " · voting history: " + vjPhaseShort(vjV) : "");
  const eligTxt = se ? (se.eligible ? "eligible" : "blocked: " + (se.reasons.length ? se.reasons.join("; ") : "not eligible")) : "not reported";
  const rows = [];
  rows.push(["Bonds", esc(bondTxt), ""]);
  rows.push(["Spending", esc(spendTxt), ""]);
  rows.push(["Node", esc(nodeTxt), ""]);
  rows.push(["Finality voter", esc(voterTxt), ""]);
  rows.push(["Staking daemon", esc(dh.text), dh.tone === "ok" ? "ok" : dh.tone === "warn" ? "warn" : "mut"]);
  rows.push(["Signing eligibility", esc(eligTxt), se && !se.eligible ? "warn" : se && se.eligible ? "ok" : ""]);
  return rows;
}
function vjHealthRowsHtml(kind) {
  return vjHealthPairs(kind).map(([k, v, cls]) => krow(esc(k), `<span class="${cls || ""}">${v}</span>`)).join("");
}
function vjStatusBlockHtml(kind) {
  const s = S.status || {};
  const vj = vjProbe(kind) || {};
  const ws = walletState();
  const v = s.voter || {};
  const vjV = v.vote_journal && typeof v.vote_journal === "object" ? v.vote_journal : null;
  const phase = vj.recoverable === true ? "needs review — belongs to another device" : vj.recovery_phase === "done" ? "recovered" + (vj.recovery_at != null ? " at " + fmtDateTime(vj.recovery_at) : "") : vjPhaseShort(vj);
  const chipTxt = vj.recoverable === true ? "needs review" : vj.recovery_phase === "done" ? "recovered" : "voting history";
  const chipTone = vj.recoverable === true ? "bad" : vj.recovery_phase === "done" ? "ok" : "neutral";
  const who = kind === "voter" ? "Finality voter voting history" : "Wallet voting history";
  const rows = vjHealthPairs(kind)
    .filter(([k]) => !(k === "Finality voter" && kind === "voter" && !vjV && !v.running))
    .map(([k, val, cls]) => krow(esc(k), `<span class="${cls || ""}">${val}</span>`));
  return `<div class="card vj-status-card" id="vjStatus${kind === "voter" ? "Voter" : "Wallet"}" role="group" aria-label="Recovery and signing status">
    <div class="card-h"><div class="card-ic">${icon("shield")}</div><h2>Recovery &amp; signing status</h2><span class="sp"></span><span class="chip ${chipTone}">${esc(chipTxt)}</span></div>
    <div class="rows tight">
      ${krow(esc(who), esc(phase))}
      ${rows.join("")}
    </div>
    <div class="note mt8">Automatic attestations, registration and attestations are shown separately: a running process alone does not mean an attestation was made. Spending is only locked while restricted automatic attestations run.</div>
  </div>`;
}

/* ---- review modal ---- */
function vjCodeMessage(code) {
  const raw = vjSafeCode(code);
  const hit = Object.prototype.hasOwnProperty.call(VJ_BLOCKED, raw) ? VJ_BLOCKED[raw] : null;
  const message = hit ? hit[0] : "Recovery was blocked.";
  const next = hit ? hit[1] : "Nothing was changed. Close and review again; if it keeps happening, seek help.";
  return { code: raw, message, next, noChange: raw !== "io" };
}
function vjDeviceCredState() {
  if (nativeHas("deviceSecure")) {
    let ok = false;
    try { ok = nativeDeviceSecure(); } catch (e) { ok = false; }
    return ok ? { ok: true, text: "ready — device lock confirmed when you tap Recover" } : { ok: false, text: "no device screen lock — set one in Android Settings first" };
  }
  if (nativeHas("recoverVoteJournal")) return { ok: true, text: "ready — checked in the app when you tap Recover" };
  return { ok: false, text: "available in the Gabara Z0 Node app (device lock required)" };
}
function vjPreconditions(kind) {
  const s = S.status || {};
  const wl = s.wallet || {};
  const ws = walletState();
  const n = s.node || {};
  const v = s.voter || {};
  const vj = vjProbe(kind) || {};
  const rows = [];
  let blocked = false;
  const add = (key, label, value, tone, html) => {
    rows.push({ key, label, value, tone, html });
  };
  const dc = vjDeviceCredState();
  add("device", "Owner authentication (device credential)", dc.text, dc.ok ? "ok" : "bad");
  if (!dc.ok) blocked = true;
  const rec = vjRecoverable(kind);
  add("journal", "Voting history binding", rec ? "written on a different device/installation — confirmed" : "not recoverable here (" + vjStatusLabel(vj.status) + ")", rec ? "ok" : "bad");
  if (!rec) blocked = true;
  if (kind === "wallet") {
    const modeOk = ws.mode === "full";
    add("wallet", "Wallet", ws.unlocked ? (modeOk ? "unlocked" : "unlocked — wallet mode must be full (now " + vjSafeCode(ws.mode) + ")") : "locked — unlock the wallet first", ws.unlocked && modeOk ? "ok" : "bad");
    if (!ws.unlocked || !modeOk) blocked = true;
    const sy = walletSyncInfo(ws);
    const syncBad = sy.errorActive || sy.stale;
    add("sync", "Wallet scan", syncBad ? (sy.stale ? "stale — wait for the next successful scan" : "error — wait for the next successful scan") : "fresh", syncBad ? "bad" : "ok");
    if (syncBad) blocked = true;
    const freshLeft = num(wl.fresh_secs_left, 0);
    const freshOk = freshLeft > 1 || !!(S.freshUntil && S.freshUntil > Date.now() / 1000 + 1);
    add("fresh", "Wallet passphrase confirmation", freshOk ? "fresh — " + Math.max(1, Math.floor(freshLeft)) + " s left" : "needs confirmation — you will be asked for the wallet passphrase when you tap Recover", freshOk ? "ok" : "warn");
  } else {
    add("fresh", "Wallet passphrase confirmation", "not applicable (no wallet passphrase needed for the voter path)", "neutral");
  }
  const bk = vjBackupInfo(kind);
  const bkBtn = `<button type="button" class="btn btn-ghost btn-sm vj-export-btn" onclick="vjExportBackup()">Export app backup</button>`;
  // v3.2.0 (live tablet finding): when the backup is missing or not current, the status text is a
  // keyboard-reachable button too, so a tap anywhere on the "Current backup" value (not only on the
  // small Export app backup button) opens the export dialog.
  const tapAct = `role="button" tabindex="0" onclick="vjExportBackup()" onkeydown="if(event.key==='Enter'||event.key===' '){event.preventDefault();vjExportBackup();}"`;
  const bkHtml = bk.match === true ? `<span class="ok">verified for this journal</span> ${bkBtn}` : `<span class="warn vj-export-tap" ${tapAct} title="Export a current app backup">${bk.has ? "not current" : "missing"} — export an app backup</span> ${bkBtn}`;
  add("backup", "Current backup", "", bk.match === true ? "ok" : "warn", bkHtml);
  if (bk.match !== true) blocked = true;
  const ns = nodeSyncState(s);
  add("node", "Node synced", ns === "synced" ? "synced · height " + fmtN(n.height) : syncLabel(ns), ns === "synced" ? "ok" : "bad");
  if (ns !== "synced") blocked = true;
  const starting = wl.daemon_starting === true;
  if (kind === "wallet") {
    add("writers", "Staking daemon", starting ? "starting" : wl.daemon_running === true ? "running — it will be stopped before recovery" : "stopped", starting ? "bad" : wl.daemon_running === true ? "warn" : "ok");
  } else {
    add("writers", "Node & voter", n.running === true || v.running === true ? "will be paused during recovery" : "stopped", "warn");
  }
  if (starting) blocked = true;
  const busy = wl.busy_job != null || ws.busy;
  add("busy", "Wallet operations", busy ? "a wallet operation is running — wait for it to finish" : "none running", busy ? "bad" : "ok");
  if (busy) blocked = true;
  const restore = ws.restorePending === true;
  const upd = wl.update_pending === true;
  add("pending", "Restore / update", restore ? "restore pending — finish that first" : upd ? "app update pending — finish the update first" : "none pending", restore || upd ? "bad" : "ok");
  if (restore || upd) blocked = true;
  const inProg = vj.recovery_phase === "in_progress";
  const aside = vj.aside && typeof vj.aside === "object" ? vj.aside : {};
  add("archive", "Preserved archive", inProg ? "recovery in progress — wait for it to finish or retry" : aside.present === true ? (aside.identical_to_live === true ? "identical copy present (resume)" : "a preserved archive exists") : "none", inProg ? "warn" : "neutral");
  if (inProg) blocked = true;
  const st = s.system || {};
  const availKb = numOrNull(st.storage_avail_kb);
  const size = numOrNull(vj.size);
  const availB = availKb != null ? availKb * 1024 : null;
  const needB = (size != null ? size * 3 : 0) + 4 * 1048576;
  const stTxt = availB == null ? "free space not reported" : availB >= needB ? "enough free space (" + fmtBytes(availB) + " free)" : "low — free some storage first (" + fmtBytes(availB) + " free)";
  add("storage", "Storage", stTxt, availB == null ? "neutral" : availB >= needB ? "ok" : "warn");
  return { rows, blocked };
}
function vjReviewDigest(kind) {
  const vj = vjProbe(kind) || {};
  const hex64 = (v) => typeof v === "string" && /^[0-9a-f]{64}$/.test(v);
  if (hex64(vj.digest)) return vj.digest;
  const aside = vj.aside && typeof vj.aside === "object" ? vj.aside : {};
  if (hex64(aside.digest)) return aside.digest;
  const st = S.vj && S.vj.preflight && S.vj.preflight.result;
  if (st && typeof st === "object" && hex64(st.digest)) return st.digest;
  return null;
}
function vjPreflightOutcome(r) {
  if (!r || typeof r !== "object") return { state: "error", ok: false, code: "unknown", message: "No response from the preflight check.", next: "Close and review again, then retry." };
  const res = r.result && typeof r.result === "object" ? r.result : typeof r.result === "string" ? parseNativeJson(r.result) : null;
  if (res && res.ok === true && res.status === "prepared") {
    return {
      state: "ok",
      ok: true,
      would: res.would === "already_migrated" ? "already_migrated" : "migrate",
      records: numOrNull(res.records),
      floor: numOrNull(res.floor),
      writer_locked: res.writer_locked === true,
      continuity: res.continuity && typeof res.continuity === "object" ? res.continuity : null,
    };
  }
  if (res && res.ok === false) {
    const code = res.error && typeof res.error === "object" ? res.error.code : null;
    return Object.assign({ state: "blocked", ok: false }, vjCodeMessage(code));
  }
  if (r.ok === true && !res) return { state: "error", ok: false, code: "unknown", message: "The preflight check returned no result.", next: "Close and review again, then retry." };
  const msg = vjSafeText(r.error || (res && res.error && res.error.message) || "");
  return { state: "error", ok: false, code: "preflight_failed", message: msg ? "Preflight could not run: " + msg : "The preflight check could not run.", next: "Close and review again; check the wallet, node and backup, then retry." };
}
async function vjPrepare(kind) {
  if (nativeHas("preflightVoteJournal")) {
    let raw;
    try {
      raw = await Promise.resolve(Z0Native.preflightVoteJournal(kind));
    } catch (e) {
      return { ok: false, result: null, error: "The app could not run the preflight check" };
    }
    const j = parseNativeJson(raw);
    return j && typeof j === "object" ? j : { ok: false, result: null, error: "Unexpected preflight response from the app" };
  }
  try {
    return await postJ("/api/wallet/vote-journal/prepare", { kind });
  } catch (e) {
    return { ok: false, result: null, error: (e && e.message) || "Preflight failed" };
  }
}
function vjCanRecover() {
  const st = S.vj;
  if (!st || st.recovering) return false;
  if (!st.confirm) return false;
  if (!st.preflight || vjPreflightOutcome(st.preflight).ok !== true) return false;
  return !vjPreconditions(st.kind).blocked;
}
function vjUpdateReviewButtons() {
  const b = $("vjRecoverBtn");
  if (b) b.disabled = !vjCanRecover();
}
function vjUpdateReviewPreflight() {
  const el = $("vjPreflight");
  if (!el) return;
  const st = S.vj || {};
  if (st.state !== "done") {
    el.innerHTML = `<div class="loading"><span class="spinner"></span>Checking the recovery preflight…</div>`;
    vjUpdateReviewButtons();
    return;
  }
  const o = vjPreflightOutcome(st.preflight);
  let html;
  if (o.ok && o.would === "already_migrated") {
    html = `<div class="banner ok" role="status">${icon("check-circle")}<div class="bn-body"><b>Preflight passed:</b> this voting history is already recovered on this device — no changes are needed.</div></div>`;
  } else if (o.ok) {
    const c = o.continuity || {};
    const cont = [c.checked_periods != null ? c.checked_periods + " period(s) checked" : "", c.unchecked_periods != null ? c.unchecked_periods + " unchecked" : "", c.links_checked != null ? c.links_checked + " link(s) checked" : ""].filter(Boolean).join(" · ");
    html = `<div class="banner ok" role="status">${icon("check-circle")}<div class="bn-body"><b>Preflight passed: ready to migrate</b> — ${o.records != null ? esc(String(o.records)) + " record(s)" : "records counted"}${o.floor != null ? ", floor slot " + esc(String(o.floor)) : ""}.${cont ? " Continuity: " + esc(cont) + "." : ""}${o.writer_locked ? " A writer still holds the journal; recovery waits for it to stop." : ""}</div></div>`;
  } else {
    const cls = o.state === "blocked" ? "bad" : "warn";
    html = `<div class="banner ${cls}" role="alert">${icon("alert")}<div class="bn-body"><b>Preflight blocked (${esc(o.code)}):</b> ${esc(o.message)}<div class="note mt8">Next safe action: ${esc(o.next || "Close and review again.")}</div></div></div>`;
  }
  el.innerHTML = html;
  vjUpdateReviewButtons();
}
function vjExportBackup() {
  openExportBackupModal();
}
function vjRenderReview() {
  const st = S.vj;
  if (!st) return;
  const kind = st.kind;
  const voter = kind === "voter";
  const liveName = voter ? "votes" : "z0-wallet.votes";
  const oldName = voter ? "votes.old" : "z0-wallet.votes.old";
  const otherKind = voter ? "wallet" : "voter";
  const pc = vjPreconditions(kind);
  const rowHtml = (r) => `<div class="krow vj-pre vj-pre-${esc(r.key)}" data-vj-pre="${esc(r.key)}" data-tone="${esc(r.tone || "neutral")}"><span class="kk">${esc(r.label)}</span><span class="kv">${r.html != null ? r.html : `<span class="${r.tone === "bad" ? "bad" : r.tone === "warn" ? "warn" : r.tone === "ok" ? "ok" : "mut"}">${esc(r.value)}</span>`}</span></div>`;
  const otherNote = vjRecoverable(otherKind) ? ` The ${voter ? "wallet's" : "finality voter's"} voting history also belongs to another device and needs its own review.` : "";
  const html = `${modalHead(VJ_COPY.review, "shield", (voter ? "Finality voter voting history" : "Wallet voting history") + " — read-only until you confirm the recovery at the end.")}
    <div class="modal-body vj-review">
      <div class="banner bad vj-blocker" role="alert">${icon("alert")}<div class="bn-body"><b>${esc(VJ_COPY.title)}</b><div>${esc(VJ_COPY.body)}</div><div class="note mt8">${voter ? "The finality voter stopped because its voting history was written on a different device or installation." : "The staking daemon stopped because the wallet's voting history was written on a different device or installation."} Nothing has been changed.${esc(otherNote)}</div><div class="rowf mt8"><button type="button" class="btn btn-ghost" onclick="vjOpenDetails('${kind}')">${esc(VJ_COPY.details)}</button></div></div></div>

      <h3 class="vj-h">Owner confirmation</h3>
      <label class="check vj-check" for="vjConfirm"><input type="checkbox" id="vjConfirm" ${st.confirm ? "checked" : ""} onchange="S.vj.confirm=this.checked;vjUpdateReviewButtons()"><span>${esc(VJ_COPY.checkbox)}</span></label>
      <div class="note">Closing the previous signer's window is not enough: disable autostart, the daemon service and any scheduled task or auto-launch on that device. The app cannot verify this — it is your confirmation. A valid older copy does not prove no later votes exist; the signing history is cross-checked with the node before anything changes.</div>

      <h3 class="vj-h">What will change</h3>
      <div class="rows tight">
        ${krow("New installation id", "A new voting history for this device is created with a new installation id, bound to this device.")}
        ${krow("Records and floor", "Every vote record and the finality floor are carried over unchanged.")}
        ${krow("Original kept", `The original <code>${esc(liveName)}</code> is kept byte-for-byte under its <code>${esc(oldName)}</code> name.`)}
        ${krow("Nothing started automatically", "Automatic attestations stay stopped; you start them later from Staking &amp; Voting after confirming consent.")}
        ${krow("Current-period key", "The current-period key remains the old registration until the next registration window; the new installation can vote from the next registration window.")}
        ${krow("Rewards", "No reward is promised. " + esc(VJ_COPY.noReward))}
        ${krow("Preserved archive", "The preserved <code>.old</code> file is never overwritten; the recovery cannot be undone by hand.")}
      </div>
      <h3 class="vj-h">What does not change</h3>
      <div class="note">The wallet, staking keystore, staking journal (<code>.stakesign</code>), registrations, staking log, voter key and journal (unless the voter history is recovered too), bonds, spending lock state, settings and chain data are not changed. Recovery never unlocks spending and never moves funds.</div>

      <h3 class="vj-h">Preconditions</h3>
      <div class="rows tight vj-pc">${pc.rows.map(rowHtml).join("")}</div>
      <div class="note mt8">${esc(VJ_COPY.lockedNote)}.</div>

      <h3 class="vj-h">Preflight check</h3>
      <div id="vjPreflight" class="vj-preflight" aria-live="polite"></div>

      <h3 class="vj-h">Current health (independent of this voting history)</h3>
      <div class="rows tight" id="vjHealthRows">${vjHealthRowsHtml(kind)}</div>
    </div>
    <div class="modal-foot">
      <button type="button" class="btn btn-ghost" onclick="closeOverlay()">${esc(VJ_COPY.cancel)}</button>
      <button type="button" class="btn btn-ghost" onclick="vjOpenDetails('${kind}')">${esc(VJ_COPY.details)}</button>
      <span class="sp"></span>
      <button type="button" class="btn btn-primary" id="vjRecoverBtn" disabled onclick="vjRecoverClick()">${icon("shield")}${esc(VJ_COPY.recover)}</button>
    </div>`;
  openOverlay(html, "wide vj-modal");
  vjFinishModal();
  vjUpdateReviewPreflight();
  vjUpdateReviewButtons();
}
function vjOpenReview(kind) {
  kind = kind === "voter" ? "voter" : "wallet";
  S.vj = { kind, confirm: false, preflight: null, state: "checking", recovering: false, seq: (S.vj && S.vj.seq ? S.vj.seq : 0) + 1 };
  vjRenderReview();
  vjPrepareRun(kind);
}
async function vjPrepareRun(kind) {
  const st = S.vj;
  if (!st || st.kind !== kind) return;
  const seq = (st.seq = (st.seq || 0) + 1);
  st.state = "checking";
  st.preflight = null;
  vjUpdateReviewPreflight();
  let r;
  try {
    r = await vjPrepare(kind);
  } catch (e) {
    r = { ok: false, result: null, error: (e && e.message) || "Preflight failed" };
  }
  if (!S.vj || S.vj !== st || st.kind !== kind || st.seq !== seq) return;
  st.preflight = r;
  st.state = "done";
  vjUpdateReviewPreflight();
}
function vjShowProgress(kind) {
  const html = `${modalHead("Recovery in progress", "refresh", kind === "voter" ? "Finality voter voting history" : "Wallet voting history")}
    <div class="modal-body"><div class="banner info" role="status">${icon("refresh")}<div class="bn-body"><b>Recovering the voting history…</b><div class="note mt8">Confirm the device credential if Android asks. Keep the app open — this can take a few seconds.</div></div></div>
    <div class="loading mt12"><span class="spinner"></span>Working…</div></div>`;
  openOverlay(html, "wide vj-modal");
  vjFinishModal();
}
function vjShowSuccess(kind, result) {
  const already = result && result.status === "already_migrated";
  const records = numOrNull(result && result.records);
  const floor = numOrNull(result && result.floor);
  const oldName = kind === "voter" ? "votes.old" : "z0-wallet.votes.old";
  const se = vjSignEligibility();
  const startBtn = se && se.eligible ? `<button type="button" class="btn btn-primary" onclick="closeOverlay();startDaemonFlow()">${icon("layers")}Start automatic attestations</button>` : "";
  const html = `${modalHead("Voting history recovered", "check-circle", kind === "voter" ? "Finality voter voting history" : "Wallet voting history")}
    <div class="modal-body">
      <div class="banner ok" role="status">${icon("check-circle")}<div class="bn-body"><b>${esc(VJ_COPY.recovered)}</b></div></div>
      ${already ? `<div class="banner info mt8">${icon("info")}<div class="bn-body">This voting history was already recovered on this device — no changes were needed.</div></div>` : ""}
      <div class="rows tight mt12">
        ${krow("Original preserved", `kept byte-for-byte as <code>${esc(oldName)}</code>`)}
        ${records != null ? krow("Records carried", esc(String(records))) : ""}
        ${floor != null ? krow("Finality floor carried", "slot " + esc(String(floor))) : ""}
        ${krow("Automatic attestations", "not started — start them from Staking &amp; Voting when ready")}
        ${krow("Current-period key", "remains the old registration until the next registration window")}
      </div>
      <div class="note mt8">${esc(VJ_COPY.noReward)}</div>
    </div>
    <div class="modal-foot"><button type="button" class="btn btn-ghost" onclick="closeOverlay()">Close</button>${startBtn}</div>`;
  openOverlay(html, "wide vj-modal");
  vjFinishModal();
}
function vjShowFailure(kind, info, result) {
  const html = `${modalHead("Recovery not completed", "alert", kind === "voter" ? "Finality voter voting history" : "Wallet voting history")}
    <div class="modal-body">
      <div class="banner bad" role="alert">${icon("alert")}<div class="bn-body"><b>${esc(info.message)}</b>${info.noChange ? `<div class="note mt8">Nothing was changed.</div>` : ""}</div></div>
      <div class="rows tight mt12">
        ${krow("Result code", `<code>${esc(info.code)}</code>`)}
        ${krow("Next safe action", esc(info.next))}
      </div>
      <div class="note mt8">${esc(VJ_COPY.noReward)}</div>
    </div>
    <div class="modal-foot"><button type="button" class="btn btn-ghost" onclick="vjOpenDetails('${kind}')">${esc(VJ_COPY.details)}</button><span class="sp"></span><button type="button" class="btn btn-ghost" onclick="closeOverlay()">Close</button><button type="button" class="btn btn-primary" onclick="vjOpenReview('${kind}')">Retry</button></div>`;
  openOverlay(html, "wide vj-modal");
  vjFinishModal();
}
async function vjRecoverClick() {
  const st = S.vj;
  if (!st || st.recovering) return;
  if (!vjCanRecover()) return;
  const kind = st.kind;
  const digest = vjReviewDigest(kind);
  if (!digest) {
    vjShowFailure(kind, { code: "state_changed", message: "The voting history could not be identified for recovery.", next: "Close and open Review recovery again.", noChange: true }, null);
    return;
  }
  st.recovering = true;
  const btn = $("vjRecoverBtn");
  if (btn) btn.disabled = true;
  if (kind === "wallet") {
    const wl = (S.status && S.status.wallet) || {};
    const freshLeft = num(wl.fresh_secs_left, 0);
    const freshOk = freshLeft > 1 || !!(S.freshUntil && S.freshUntil > Date.now() / 1000 + 1);
    if (!freshOk) {
      const ok = await reauth("Confirm your wallet passphrase to recover the voting history.");
      if (!ok) {
        st.recovering = false;
        vjRenderReview();
        return;
      }
    }
  }
  await vjRunRecover(kind, digest, 1);
}
async function vjRunRecover(kind, digest, attempt) {
  const st = S.vj;
  if (st) st.recovering = true;
  vjShowProgress(kind);
  await sleep(40);
  let raw;
  try {
    if (nativeHas("recoverVoteJournal")) raw = await Promise.resolve(Z0Native.recoverVoteJournal(kind, digest));
    else raw = await postJ("/api/wallet/vote-journal/recover", { kind, expect_digest: digest, confirm: true });
  } catch (e) {
    raw = null;
  }
  const res = parseNativeJson(raw);
  if (S.vj) S.vj.recovering = false;
  if (!res || typeof res !== "object") {
    try { await refreshStatus(true); } catch (e) {}
    renderView(false);
    vjShowFailure(kind, { code: "io", message: "The app did not return a recovery result.", next: "Close and try again.", noChange: false }, null);
    return;
  }
  const result = res.result && typeof res.result === "object" ? res.result : typeof res.result === "string" ? parseNativeJson(res.result) : null;
  const errText = typeof res.error === "string" ? res.error : "";
  if (kind === "wallet" && attempt < 2 && /reauth required/i.test(errText)) {
    const ok = await reauth("Confirm your wallet passphrase to recover the voting history.");
    if (ok) {
      await vjRunRecover(kind, vjReviewDigest(kind) || digest, attempt + 1);
      return;
    }
    vjOpenReview(kind);
    return;
  }
  try { await refreshStatus(true); } catch (e) {}
  renderView(false);
  if (res.ok === true && result && result.ok === true) {
    vjShowSuccess(kind, result);
    return;
  }
  if (result && result.ok === false) {
    const code = result.error && typeof result.error === "object" ? result.error.code : null;
    vjShowFailure(kind, vjCodeMessage(code), result);
    return;
  }
  // Local bridge/app refusal without a helper result ({ok:false,error,code}): known helper codes
  // keep their short safe wording; anything else shows the sanitized short reason.
  const bridgeCode = typeof res.code === "string" ? vjSafeCode(res.code) : "";
  if (bridgeCode && Object.prototype.hasOwnProperty.call(VJ_BLOCKED, bridgeCode)) {
    vjShowFailure(kind, vjCodeMessage(bridgeCode), null);
    return;
  }
  const msg = vjSafeText(errText);
  vjShowFailure(kind, { code: "bridge", message: msg || "The recovery did not complete.", next: "Nothing was changed. Close and review again, then retry.", noChange: true }, null);
}

/* ------------------------------------------------------------------------------------------------
   6. Charts (canvas, local; drawn only for visible canvases; DPR aware; theme aware)
   ------------------------------------------------------------------------------------------------ */
function cssVar(name, fb) {
  try {
    const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    return v || fb;
  } catch (e) {
    return fb;
  }
}
function chartColors() {
  const light = document.documentElement.getAttribute("data-theme") === "light";
  return {
    em: cssVar("--emerald", light ? "#059669" : "#34d399"),
    em2: cssVar("--emerald-2", light ? "#047857" : "#10b981"),
    blue: cssVar("--blue", light ? "#2563eb" : "#5b9dff"),
    amber: cssVar("--amber", light ? "#b45309" : "#fbbf24"),
    red: cssVar("--red", light ? "#dc2626" : "#f87171"),
    violet: cssVar("--violet", light ? "#7c3aed" : "#a78bfa"),
    cyan: cssVar("--cyan", light ? "#0891b2" : "#22d3ee"),
    mut: cssVar("--mut", "#8a9bb8"),
    dim: cssVar("--dim", "#687894"),
    grid: light ? "rgba(15,23,42,.08)" : "rgba(148,163,184,.12)",
    fg: cssVar("--fg-2", "#bcc9e0"),
    surface: cssVar("--surface-2", "#131d33"),
  };
}
function rgba(hex, a) {
  hex = String(hex || "").trim();
  if (hex.startsWith("#")) {
    let h = hex.slice(1);
    if (h.length === 3) h = h.split("").map((c) => c + c).join("");
    const n = parseInt(h.slice(0, 6), 16);
    if (Number.isFinite(n)) return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`;
  }
  return hex;
}
function setupCanvas(cv) {
  const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
  const rect = cv.getBoundingClientRect();
  const w = Math.max(60, Math.round(rect.width || cv.clientWidth || 300));
  const h = Math.max(60, Math.round(rect.height || cv.clientHeight || 150));
  cv.width = Math.round(w * dpr);
  cv.height = Math.round(h * dpr);
  const ctx = cv.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}
function niceNum(range, round) {
  if (!(range > 0)) return 1;
  const exp = Math.floor(Math.log10(range));
  const f = range / Math.pow(10, exp);
  let nf;
  if (round) nf = f < 1.5 ? 1 : f < 3 ? 2 : f < 7 ? 5 : 10;
  else nf = f <= 1 ? 1 : f <= 2 ? 2 : f <= 5 ? 5 : 10;
  return nf * Math.pow(10, exp);
}
function axisRange(min, max, pad) {
  if (!Number.isFinite(min) || !Number.isFinite(max)) return { min: 0, max: 1, step: 0.25 };
  if (min === max) {
    const d = Math.abs(min) > 0 ? Math.abs(min) * 0.1 : 1;
    min -= d;
    max += d;
  }
  const span = max - min;
  const lo = min - span * (pad == null ? 0.08 : pad);
  const hi = max + span * (pad == null ? 0.08 : pad);
  const step = niceNum((hi - lo) / 4, true);
  return { min: Math.floor(lo / step) * step, max: Math.ceil(hi / step) * step, step };
}
function chartTimeLabel(t, spanSecs) {
  try {
    const d = new Date(t * 1000);
    if (spanSecs > 36 * 3600) return d.toLocaleDateString([], { day: "2-digit", month: "short" });
    return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  } catch (e) {
    return "";
  }
}
/* spec: { series:[{points:[[x,y]...], color, fill, axis:"left"|"right", dash}], leftFmt, rightFmt, xLabel? } */
function drawLineChart(cv, spec) {
  const { ctx, w, h } = setupCanvas(cv);
  const c = chartColors();
  const C = spec.colors || c;
  const series = (spec.series || []).filter((s) => s && Array.isArray(s.points) && s.points.length);
  if (!series.length) return false;
  const hasRight = series.some((s) => s.axis === "right");
  const m = { l: 50, r: hasRight ? 50 : 14, t: 12, b: 24 };
  const xs = series.flatMap((s) => s.points.map((p) => p[0])).filter((x) => Number.isFinite(x));
  const xmin = Math.min(...xs);
  const xmax = Math.max(...xs);
  const xspan = Math.max(1e-9, xmax - xmin);
  const ranges = {};
  for (const ax of ["left", "right"]) {
    const ss = series.filter((s) => (s.axis === "right" ? "right" : "left") === ax);
    if (!ss.length) continue;
    const ys = ss.flatMap((s) => s.points.map((p) => p[1])).filter((y) => y != null && Number.isFinite(y));
    if (!ys.length) continue;
    let r = axisRange(Math.min(...ys), Math.max(...ys), 0.1);
    if (spec.zero && ax === "left") {
      r.min = 0;
      r.max = Math.max(r.max, r.step * 2);
    }
    ranges[ax] = r;
  }
  if (!ranges.left) ranges.left = ranges.right || { min: 0, max: 1, step: 0.25 };
  if (spec.leftMin != null) ranges.left.min = spec.leftMin;
  if (spec.leftMax != null) ranges.left.max = spec.leftMax;
  if (ranges.left.max <= ranges.left.min) ranges.left.max = ranges.left.min + 1;
  const fmtL = spec.leftFmt || ((v) => (Math.abs(v) >= 100 ? Math.round(v).toString() : Math.abs(v) >= 10 ? v.toFixed(0) : v.toFixed(1)));
  const fmtR = spec.rightFmt || fmtL;
  ctx.font = '11px system-ui,-apple-system,"Segoe UI",Roboto,sans-serif';
  // Size the side margins from the widest tick label actually drawn, so long labels such as
  // "0.48 MH/s" or "50.8 GB" are never clipped at the canvas edge.
  try {
    let lw = 0;
    for (let i = 0; i <= 4; i++) {
      const v = ranges.left.min + ((ranges.left.max - ranges.left.min) * i) / 4;
      lw = Math.max(lw, ctx.measureText(fmtL(v)).width);
    }
    m.l = clamp(Math.ceil(lw) + 14, 42, 116);
    if (ranges.right) {
      let rw = 0;
      for (let i = 0; i <= 4; i++) {
        const v = ranges.right.min + ((ranges.right.max - ranges.right.min) * i) / 4;
        rw = Math.max(rw, ctx.measureText(fmtR(v)).width);
      }
      m.r = clamp(Math.ceil(rw) + 14, 42, 96);
    }
  } catch (e) {}
  const pw = w - m.l - m.r;
  const ph = h - m.t - m.b;
  if (pw < 20 || ph < 20) return false;
  const X = (x) => m.l + ((x - xmin) / xspan) * pw;
  const Y = (ax, y) => {
    const r = ranges[ax];
    return m.t + ph - ((y - r.min) / Math.max(1e-9, r.max - r.min)) * ph;
  };
  ctx.textBaseline = "middle";
  ctx.lineWidth = 1;
  // horizontal grid + left labels
  const rl = ranges.left;
  const steps = 4;
  for (let i = 0; i <= steps; i++) {
    const v = rl.min + ((rl.max - rl.min) * i) / steps;
    const y = Math.round(Y("left", v)) + 0.5;
    ctx.strokeStyle = C.grid;
    ctx.beginPath();
    ctx.moveTo(m.l, y);
    ctx.lineTo(w - m.r, y);
    ctx.stroke();
    ctx.fillStyle = C.mut;
    ctx.textAlign = "right";
    ctx.fillText(fmtL(v), m.l - 8, y);
  }
  if (ranges.right) {
    const rr = ranges.right;
    for (let i = 0; i <= steps; i++) {
      const v = rr.min + ((rr.max - rr.min) * i) / steps;
      const y = Math.round(Y("right", v)) + 0.5;
      ctx.fillStyle = C.mut;
      ctx.textAlign = "left";
      ctx.fillText(fmtR(v), w - m.r + 8, y);
    }
  }
  // x labels
  const ticks = Math.max(2, Math.min(5, Math.floor(pw / 90)));
  ctx.fillStyle = C.mut;
  for (let i = 0; i <= ticks; i++) {
    const x = xmin + (xspan * i) / ticks;
    const px = X(x);
    ctx.strokeStyle = C.grid;
    ctx.beginPath();
    ctx.moveTo(Math.round(px) + 0.5, m.t);
    ctx.lineTo(Math.round(px) + 0.5, m.t + ph);
    ctx.stroke();
    ctx.textAlign = i === 0 ? "left" : i === ticks ? "right" : "center";
    ctx.fillText(spec.xFmt ? spec.xFmt(x, xspan) : chartTimeLabel(x, xspan), px, h - 9);
  }
  ctx.textAlign = "center";
  // series
  for (const s of series) {
    const ax = s.axis === "right" ? "right" : "left";
    const col = s.color || C.em;
    const pts = s.points.filter((p) => p[1] != null && Number.isFinite(p[1]));
    if (!pts.length) continue;
    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    ctx.save();
    ctx.beginPath();
    ctx.rect(m.l, m.t - 2, pw, ph + 4);
    ctx.clip();
    if (s.fill) {
      const g = ctx.createLinearGradient(0, m.t, 0, m.t + ph);
      g.addColorStop(0, rgba(col, 0.3));
      g.addColorStop(1, rgba(col, 0.02));
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.moveTo(X(pts[0][0]), m.t + ph);
      for (const p of pts) ctx.lineTo(X(p[0]), Y(ax, p[1]));
      ctx.lineTo(X(pts[pts.length - 1][0]), m.t + ph);
      ctx.closePath();
      ctx.fill();
    }
    ctx.strokeStyle = col;
    ctx.lineWidth = s.width || 2.2;
    if (s.dash) ctx.setLineDash([5, 4]);
    ctx.beginPath();
    let started = false;
    for (const p of pts) {
      const px = X(p[0]);
      const py = Y(ax, p[1]);
      if (!started) {
        ctx.moveTo(px, py);
        started = true;
      } else ctx.lineTo(px, py);
    }
    ctx.stroke();
    ctx.setLineDash([]);
    const last = pts[pts.length - 1];
    const lx = X(last[0]);
    const ly = Y(ax, last[1]);
    ctx.fillStyle = rgba(col, 0.25);
    ctx.beginPath();
    ctx.arc(lx, ly, 6.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = col;
    ctx.beginPath();
    ctx.arc(lx, ly, 3.2, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }
  return true;
}
/* spec: { bars:[{label, value, sub}], color, fmt } */
function drawBarChart(cv, spec) {
  const { ctx, w, h } = setupCanvas(cv);
  const c = chartColors();
  const bars = (spec.bars || []).filter(Boolean);
  if (!bars.length) return false;
  const m = { l: 50, r: 14, t: 14, b: 26 };
  const pw = w - m.l - m.r;
  const ph = h - m.t - m.b;
  if (pw < 20 || ph < 20) return false;
  const vals = bars.map((b) => Number(b.value) || 0);
  const maxV = Math.max(...vals, 1e-9);
  const r = axisRange(0, maxV, 0.02);
  r.min = 0;
  const fmt = spec.fmt || ((v) => (v >= 1000 ? (v / 1000).toFixed(1) + "k" : v >= 10 ? v.toFixed(0) : v.toFixed(2)));
  const Y = (v) => m.t + ph - ((v - r.min) / Math.max(1e-9, r.max - r.min)) * ph;
  ctx.font = '11px system-ui,-apple-system,"Segoe UI",Roboto,sans-serif';
  ctx.textBaseline = "middle";
  for (let i = 0; i <= 4; i++) {
    const v = r.min + ((r.max - r.min) * i) / 4;
    const y = Math.round(Y(v)) + 0.5;
    ctx.strokeStyle = c.grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(m.l, y);
    ctx.lineTo(w - m.r, y);
    ctx.stroke();
    ctx.fillStyle = c.mut;
    ctx.textAlign = "right";
    ctx.fillText(fmt(v), m.l - 8, y);
  }
  const n = bars.length;
  const slot = pw / n;
  const bw = Math.max(4, Math.min(spec.maxBar || 42, slot * 0.56));
  const base = m.t + ph;
  const col = spec.color || c.em;
  const col2 = spec.color2 || c.blue;
  bars.forEach((b, i) => {
    const v = Number(b.value) || 0;
    const x = m.l + slot * i + (slot - bw) / 2;
    const y = Y(v);
    const bh = Math.max(v > 0 ? 2 : 0, base - y);
    if (bh > 0) {
      const g = ctx.createLinearGradient(0, y, 0, base);
      g.addColorStop(0, rgba(col, 0.98));
      g.addColorStop(1, rgba(col, 0.38));
      ctx.fillStyle = g;
      const rr = Math.min(5, bw / 2, bh);
      ctx.beginPath();
      ctx.moveTo(x, base);
      ctx.lineTo(x, y + rr);
      ctx.quadraticCurveTo(x, y, x + rr, y);
      ctx.lineTo(x + bw - rr, y);
      ctx.quadraticCurveTo(x + bw, y, x + bw, y + rr);
      ctx.lineTo(x + bw, base);
      ctx.closePath();
      ctx.fill();
      if (i === n - 1 || (spec.highlight != null && spec.highlight === i)) {
        ctx.strokeStyle = rgba(col2, 0.9);
        ctx.lineWidth = 1.5;
        ctx.stroke();
      }
    } else {
      ctx.fillStyle = rgba(c.mut, 0.35);
      ctx.fillRect(x, base - 1.5, bw, 1.5);
    }
    if (spec.showLabels !== false) {
      const every = Math.max(1, Math.ceil(n / Math.max(2, Math.floor(pw / 52))));
      if (i % every === 0 || i === n - 1) {
        ctx.fillStyle = c.mut;
        ctx.textAlign = "center";
        const lab = String(b.label == null ? "" : b.label);
        ctx.fillText(lab.length > 9 ? lab.slice(0, 8) + "…" : lab, x + bw / 2, h - 9);
      }
    }
  });
  return true;
}
function paintCharts() {
  const nodes = document.querySelectorAll("canvas[data-chart]");
  for (const cv of nodes) {
    const name = cv.getAttribute("data-chart");
    const spec = S.charts[name];
    if (!spec) continue;
    try {
      if (spec.kind === "bar") drawBarChart(cv, spec.spec);
      else drawLineChart(cv, spec.spec);
    } catch (e) {}
  }
}
let resizeTimer = null;
window.addEventListener("resize", () => {
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(paintCharts, 140);
});
/* donut as inline SVG; segments [{label, value, color}] */
function donutSvg(segs, centerTop, centerSub) {
  const total = segs.reduce((a, s) => a + (Number(s.value) || 0), 0);
  const r = 52;
  const circ = 2 * Math.PI * r;
  let off = 0;
  let arcs = "";
  segs.forEach((s) => {
    const v = Number(s.value) || 0;
    if (v <= 0 || total <= 0) return;
    const frac = v / total;
    const len = Math.max(0, frac * circ - 2.5);
    arcs += `<circle cx="66" cy="66" r="${r}" fill="none" stroke="${s.color}" stroke-width="15" stroke-linecap="round" stroke-dasharray="${len.toFixed(2)} ${(circ - len).toFixed(2)}" stroke-dashoffset="${(-off).toFixed(2)}" transform="rotate(-90 66 66)"/>`;
    off += frac * circ;
  });
  if (total <= 0) arcs = `<circle cx="66" cy="66" r="${r}" fill="none" stroke="currentColor" stroke-opacity="0.15" stroke-width="15"/>`;
  return `<svg class="donut" viewBox="0 0 132 132" role="img" aria-label="Composition"><circle cx="66" cy="66" r="${r}" fill="none" stroke="currentColor" stroke-opacity="0.12" stroke-width="15"/>${arcs}<text x="66" y="64" text-anchor="middle" font-size="14" font-weight="700" fill="currentColor">${esc(centerTop || "")}</text><text x="66" y="80" text-anchor="middle" font-size="9.5" fill="currentColor" opacity="0.65">${esc(centerSub || "")}</text></svg>`;
}

/* ------------------------------------------------------------------------------------------------
   7. Wallet CLI jobs (official z0-wallet) and quiet helpers
   ------------------------------------------------------------------------------------------------ */
async function pollJob(id, onTick) {
  for (;;) {
    const j = await postJ("/api/wallet/job", { id });
    if (onTick) onTick(j);
    if (!j.running) return j;
    await sleep(850);
  }
}
async function quietJob(payload) {
  try {
    const r = await postJ("/api/wallet/cmd", payload);
    const j = await pollJob(r.id);
    return j;
  } catch (e) {
    return { exit: -1, out: "", err: e.message };
  }
}
/* ------------------------------------------------------------------------------------------------
   7b. RC10.1 — persistent wallet operation progress (send / stake and the other signing jobs)
   The dashboard server owns the job table and computes the coarse stage, genuine upstream
   percent and multi-bond counters from the official wallet CLI output. The client mirrors one
   active operation across views, dialogs and browser refreshes (restored from /api/wallet/jobs)
   and never invents a percentage: a progress bar is shown only from a genuine source.
   ------------------------------------------------------------------------------------------------ */
const OP_TRACKED_CMDS = { send: 1, stake: 1, unstake: 1, withdraw: 1, "claim-rewards": 1, consolidate: 1 };
const OP_STEPS = [
  ["prepare", "Preparing transaction"],
  ["funds", "Preparing funds"],
  ["prove", "Generating proof"],
  ["confirm", "Waiting for confirmations"],
  ["submit", "Submitting transaction"],
  ["done", "Completed"],
];
function opNowSec() {
  return Math.floor(Date.now() / 1000);
}
function opFmtElapsed(sec) {
  let s = Math.max(0, Math.floor(Number(sec) || 0));
  if (s < 60) return s + "s";
  if (s < 3600) return Math.floor(s / 60) + "m " + String(s % 60).padStart(2, "0") + "s";
  return Math.floor(s / 3600) + "h " + String(Math.floor((s % 3600) / 60)).padStart(2, "0") + "m";
}
function opTitleForName(name) {
  switch (name) {
    case "stake": return "Stake";
    case "send": return "Send payment";
    case "unstake": return "Unstake";
    case "withdraw": return "Withdraw ready bonds";
    case "claim-rewards": return "Claim rewards";
    case "consolidate": return "Consolidate";
    default: return "Wallet operation: " + (name || "wallet");
  }
}
function opTitle(op) {
  return (op && op.meta && op.meta.title) || opTitleForName(op && op.name);
}
function opIconName(op) {
  return (op && op.meta && op.meta.icon) || (op && op.name === "send" ? "send" : op && op.name === "stake" ? "layers" : "wallet");
}
function opEffectiveStage(op) {
  if (!op) return "starting";
  if (op.stale) return "failed";
  if (op.running) return op.stage || "starting";
  return op.exit === 0 ? "complete" : "failed";
}
function opStageMeta(stage) {
  switch (stage) {
    case "preparing":
    case "starting":
      return { idx: 0, label: "Preparing transaction" };
    case "preparing_funds":
      return { idx: 1, label: "Preparing funds" };
    case "proving":
      return { idx: 2, label: "Generating proof" };
    case "waiting_confirmations":
      return { idx: 3, label: "Waiting for confirmations" };
    case "submitting":
    case "finalizing":
      return { idx: 4, label: "Submitting transaction" };
    case "complete":
      return { idx: 5, label: "Completed" };
    case "failed":
    default:
      return { idx: 5, label: "Failed" };
  }
}
function opStageChips(stage) {
  const sm = opStageMeta(stage);
  const failed = stage === "failed";
  const complete = stage === "complete";
  return OP_STEPS.map(([id, label], i) => {
    let cls = "";
    if (complete) cls = "done";
    else if (failed) cls = i === 5 ? "bad" : "";
    else if (i < sm.idx) cls = "done";
    else if (i === sm.idx) cls = "on";
    const ic = cls === "done" ? icon("check-circle", "sm") : cls === "on" ? '<span class="spinner"></span>' : cls === "bad" ? icon("alert", "sm") : icon("circle", "sm");
    return `<span class="op-stage ${cls}" data-step="${id}">${ic} ${esc(label)}</span>`;
  }).join("");
}
function opCombinedText(op) {
  return [op.progress || "", op.out || "", op.err || ""].join("\n");
}
function opPlanAmountsFromText(text) {
  const out = [];
  for (const line of String(text || "").split("\n")) {
    const m = line.match(/in\s+(\d+)\s+bond\(s\):\s*(.*)$/);
    if (!m) continue;
    const re = /(\d+)\s*x\s*([0-9.]+)\s*Z0/g;
    let g;
    while ((g = re.exec(m[2]))) {
      const n = Math.min(64, +g[1]);
      const a = parseFloat(g[2]);
      if (isFinite(a) && n > 0) for (let i = 0; i < n; i++) out.push(a);
    }
  }
  return out;
}
function opElapsedSec(op) {
  if (!op) return 0;
  const start = num(op.started) || opNowSec();
  const end = op.running ? opNowSec() : num(op.ended) || opNowSec();
  return Math.max(0, end - start);
}
function opStageText(op) {
  const stage = opEffectiveStage(op);
  const b = op.bond_current != null && op.bonds_total != null ? ` — bond ${op.bond_current} of ${op.bonds_total}` : "";
  switch (stage) {
    case "preparing":
    case "starting":
      return "Preparing transaction…";
    case "preparing_funds":
      return "Preparing funds" + (b || " — building the exact note") + "…";
    case "waiting_confirmations":
      return "Waiting for confirmations" + (b ? " — preparing funds for bond " + op.bond_current + " of " + op.bonds_total : "") + "…";
    case "proving": {
      let s = "Generating proof" + (op.name === "stake" && b ? " for bond " + op.bond_current + " of " + op.bonds_total : "");
      if (op.percent != null && isFinite(Number(op.percent))) s += ` (~${Math.round(Number(op.percent))}% by the prover estimate)`;
      return s + "…";
    }
    case "submitting":
      return "Submitting transaction…";
    case "finalizing":
      return "Submitting transaction — finalizing (restarting the wallet service and automatic attestations)…";
    case "complete":
      return "Completed";
    case "failed":
      return op.stale ? "Operation state is stale — the dashboard no longer reports it as running" : "Failed";
    default:
      return "Preparing transaction…";
  }
}
/* Genuine progress only: for a stake queue it is the completed/submitted bond count reported by
   the official CLI; for a send it is the prover's own `(~NN%)` estimate printed by the official
   progress callback. When neither exists the UI shows no percentage at all. */
function opProgressInfo(op) {
  if (!op) return null;
  if (op.name === "stake") {
    const total = num(op.bonds_total);
    const sub = num(op.bonds_submitted);
    if (op.exit === 0 && total != null && total > 0) {
      const n = sub != null ? Math.min(total, sub) : total;
      return { pct: Math.max(0, Math.min(100, Math.round((100 * n) / total))), label: `${n} of ${total} bonds submitted` };
    }
    if (total != null && total > 0 && sub != null) {
      const n = Math.max(0, Math.min(total, sub));
      return { pct: Math.round((100 * n) / total), label: `${n} of ${total} bonds submitted` + (op.running && op.bond_current != null ? ` · current bond ${op.bond_current}` : "") };
    }
  }
  if (op.percent != null && isFinite(Number(op.percent))) {
    const pct = Math.max(0, Math.min(100, Math.round(Number(op.percent))));
    return { pct, label: `Prover estimate (reported by the official prover: ~${pct}%)` };
  }
  return null;
}
function opEtaInfo(op) {
  if (!op || !op.running) return null;
  const stats = (S.status && S.status.wallet && S.status.wallet.op_stats) || {};
  const elapsed = opElapsedSec(op);
  if (op.name === "send") {
    const typ = num(stats.send_secs);
    const n = num(stats.send_samples) || 0;
    if (typ != null && typ > 0 && n > 0) return { typical: typ, samples: n, remaining: Math.max(0, typ - elapsed), over: elapsed > typ, basis: n + " completed send operation" + (n === 1 ? "" : "s") };
    return null;
  }
  if (op.name === "stake") {
    const pb = num(stats.stake_secs_per_bond);
    const n = num(stats.stake_samples) || 0;
    const total = num(op.bonds_total);
    const sub = num(op.bonds_submitted);
    if (pb != null && pb > 0 && n > 0 && total != null && total > 0) {
      const typical = pb * total;
      const remBonds = Math.max(0, total - (sub != null ? sub : 0));
      let remaining = pb * remBonds;
      if (elapsed < typical) remaining = Math.min(remaining, Math.max(0, typical - elapsed));
      return { typical, perBond: pb, samples: n, remaining, over: elapsed > typical, basis: n + " completed stake operation" + (n === 1 ? "" : "s") + " (median " + opFmtElapsed(pb) + "/bond)" };
    }
    return null;
  }
  return null;
}
function opEtaText(op) {
  const e = opEtaInfo(op);
  if (!e) return "";
  if (e.over) return "Taking longer than the typical " + opFmtElapsed(e.typical) + " measured on this device (" + e.basis + ")";
  return "Estimated remaining: ~" + opFmtElapsed(e.remaining) + " (based on " + e.basis + " on this device)";
}
function opBondStats(op) {
  if (!op || (op.name !== "stake" && op.bonds_total == null)) return null;
  const total = num(op.bonds_total);
  const sub = num(op.bonds_submitted);
  const cur = num(op.bond_current);
  let plan = opPlanAmountsFromText(opCombinedText(op));
  if (!plan.length && op.meta && Array.isArray(op.meta.planAmounts)) plan = op.meta.planAmounts;
  if (!plan.length && op.meta && op.meta.bondsTotal && op.meta.bondDenom) {
    for (let i = 0; i < op.meta.bondsTotal; i++) plan.push(op.meta.bondDenom);
  }
  const remaining = total != null && sub != null ? Math.max(0, total - sub) : null;
  let staked = null;
  if (sub != null && (sub === 0 || plan.length)) staked = plan.slice(0, Math.min(sub, plan.length)).reduce((a, b) => a + b, 0);
  return { total, current: cur, submitted: sub, remaining, staked, confirmed: op.confirmed };
}
function opBondMetricsHtml(st) {
  const val = (v) => (v == null || v === "" ? "—" : String(v));
  const z = st.staked != null ? fmtZ0(Math.round(st.staked * ATOM), 6) : "—";
  const confirmed = st.confirmed != null ? String(st.confirmed) : "—";
  return `<div class="op-metrics" data-op-bonds>
    <div class="op-metric"><span class="k">Total requested bonds</span><span class="v" data-op="total">${esc(val(st.total))}</span></div>
    <div class="op-metric"><span class="k">Current bond being processed</span><span class="v" data-op="current">${esc(val(st.current))}</span></div>
    <div class="op-metric"><span class="k">Successfully submitted bonds</span><span class="v" data-op="submitted">${esc(val(st.submitted))}</span></div>
    <div class="op-metric"><span class="k">Confirmed bonds</span><span class="v" data-op="confirmed">${esc(confirmed)}</span></div>
    <div class="op-metric"><span class="k">Remaining queued bonds</span><span class="v" data-op="remaining">${esc(val(st.remaining))}</span></div>
    <div class="op-metric"><span class="k">Total amount successfully staked</span><span class="v" data-op="staked">${esc(z)}</span></div>
  </div>`;
}
function opProgressHtml(op) {
  const p = opProgressInfo(op);
  if (!p) {
    if (!op.running) return "";
    return `<div class="op-sub" data-op-progress-note>No percentage is guessed — the bar and percentage appear only when the official wallet reports a genuine prover percentage or a completed bond count.</div>`;
  }
  return `<div class="op-bar-wrap" data-op-progress-bar><div class="op-bar-meta"><span>${esc(p.label)}</span><span>${p.pct}%</span></div><div class="op-bar"><i style="width:${p.pct}%"></i></div></div>`;
}
function opProgressTail(op) {
  if (op.running) return String(op.progress || "").trim();
  return "";
}
function opCardHtml(op, modal) {
  const stage = opEffectiveStage(op);
  const elapsed = opElapsedSec(op);
  const eta = opEtaText(op);
  const tail = opProgressTail(op);
  let h = "";
  if (!modal) {
    h += `<div class="op-head">${op.running ? '<span class="spinner"></span>' : icon(stage === "failed" ? "alert" : "check-circle")}<span class="op-title">${esc(opTitle(op))}</span><span class="op-elapsed" data-op-elapsed>${opFmtElapsed(elapsed)}</span></div>`;
  } else {
    h += `<div class="op-head">${op.running ? '<span class="spinner"></span>' : icon(stage === "failed" ? "alert" : "check-circle")}<span class="op-title">${esc(opTitle(op))}</span><span class="op-elapsed" data-op-elapsed>${opFmtElapsed(elapsed)}</span></div>`;
  }
  h += `<div class="op-sub" data-op-stage-text>${esc(opStageText(op))}</div>`;
  h += `<div class="op-stages" data-op-stages>${opStageChips(stage)}</div>`;
  h += `<div class="op-sub" data-op-eta${eta ? "" : ' style="display:none"'}>${esc(eta)}</div>`;
  h += opProgressHtml(op);
  const st = opBondStats(op);
  if (st) h += opBondMetricsHtml(st);
  if (op.running) {
    if (tail) h += `<pre class="op-progress" id="jobProgress">${esc(tail)}</pre>`;
  } else {
    if (op.exit !== 0) {
      const why = String((op.err || "").trim() || (op.out || "").trim() || (op.stale ? op.error || "" : "") || "no output").trim();
      const t = why.length > 900 ? why.slice(why.length - 900) : why;
      h += `<div class="banner bad mt8">${icon("alert")}<div class="bn-body"><b>${esc(opTitle(op))} failed (exit ${esc(String(op.exit == null ? "no exit code" : op.exit))})</b><div class="note mt8" style="white-space:pre-wrap">${esc(t)}</div></div></div>`;
    } else {
      const freshTxt = op.refreshed === false
        ? "Balances and transactions were not refreshed automatically (the wallet was locked or busy) — unlock and refresh to see the latest state."
        : op.refreshed == null
          ? "The automatic balance refresh after this operation is not confirmed (for example after a page reload) — refresh the wallet to see the latest state."
          : op.name === "stake" && op.bondsRefreshed === false
            ? "Balances and transactions were refreshed automatically; the bond list was not refreshed — refresh bonds to see the latest state."
            : `Balances, transactions${op.name === "stake" ? " and bonds" : ""} were refreshed automatically.`;
      h += `<div class="banner ok mt8">${icon("check-circle")}<div class="bn-body"><b>${esc(opTitle(op))} completed.</b> ${freshTxt}</div></div>`;
    }
    if (op.out) h += `<pre class="code tall mt8" id="jobOut">${esc(op.out)}</pre>`;
    if (op.err && op.err.trim()) h += `<details class="op-details"><summary>Operation log (stderr)</summary><pre class="code">${esc(op.err)}</pre></details>`;
  }
  return h;
}
function opFootHtml(op) {
  if (!op) return `<button class="btn btn-ghost" onclick="closeOverlay()">Close</button>`;
  if (op.running) {
    return `<span class="note" style="flex:1;min-width:180px">You can close this dialog, switch pages or refresh the browser — the operation keeps running and its progress stays in the operation card.</span><button class="btn btn-ghost" onclick="closeOverlay()">Hide (runs in background)</button>`;
  }
  let btns = "";
  if (op.sensitive) {
    // Sensitive one-time output: no generic Copy and no Download; secure clipboard only.
    if (op.out) btns += `<button class="btn btn-soft" onclick="copySensitiveText((document.getElementById('jobOut')||{textContent:''}).textContent, ${JSON.stringify(opTitle(op) || op.name || "Z0 sensitive output").replace(/"/g, "&quot;")}, this)">${icon("shield-plain")}Copy securely</button>`;
  } else {
    if (op.out) btns += `<button class="btn btn-soft" onclick="copyText((document.getElementById('jobOut')||{textContent:''}).textContent)">${icon("copy")}Copy</button>`;
    const dl = op.meta && op.meta.download;
    if (dl && op.out) btns += `<button class="btn btn-blue" onclick="download(${JSON.stringify(dl).replace(/"/g, "&quot;")}, (document.getElementById('jobOut')||{textContent:''}).textContent)">${icon("download")}Download</button>`;
  }
  btns += `<button class="btn btn-ghost" onclick="closeOverlay()">Close</button>`;
  return btns;
}
function opFromStatus() {
  const wl = (S.status && S.status.wallet) || {};
  if (wl.busy_job == null) return null;
  return {
    id: wl.busy_job,
    name: wl.busy_name || "wallet",
    started: wl.busy_since != null ? wl.busy_since : opNowSec(),
    ended: 0,
    running: true,
    exit: null,
    sensitive: false,
    dry: false,
    out: "",
    err: "",
    progress: wl.busy_progress || "",
    stage: wl.busy_stage || "starting",
    percent: wl.busy_percent != null ? wl.busy_percent : null,
    bonds_total: wl.busy_bonds_total != null ? wl.busy_bonds_total : null,
    bond_current: wl.busy_bond_current != null ? wl.busy_bond_current : null,
    bonds_submitted: wl.busy_bonds_submitted != null ? wl.busy_bonds_submitted : null,
    bonds_before: null,
    meta: {},
    confirmed: null,
  };
}
function opRenderDock() {
  const el = $("opDock");
  if (!el) return;
  const op = S.op || opFromStatus();
  if (!op) {
    el.innerHTML = "";
    return;
  }
  const stage = opEffectiveStage(op);
  const hasOp = !!S.op;
  const actions = `<div class="op-actions">${hasOp ? `<button class="btn btn-ghost btn-sm" onclick="opOpenDetails()">${icon("eye")}Details</button>` : ""}${hasOp && !op.running ? `<button class="btn btn-ghost btn-sm" onclick="opDismiss()">Dismiss</button>` : ""}</div>`;
  el.innerHTML = `<div class="op-card" data-op-card data-stage="${esc(stage)}" data-op-id="${esc(String(op.id))}">${opCardHtml(op, false)}${actions}</div>`;
  const pe = el.querySelector("#jobProgress");
  if (pe) pe.scrollTop = pe.scrollHeight;
}
function opRenderAll() {
  opRenderDock();
  const op = S.op;
  const jb = $("jobBody");
  if (op && jb && jb.getAttribute("data-job-id") === String(op.id)) {
    jb.setAttribute("data-job-state", opEffectiveStage(op));
    jb.innerHTML = opCardHtml(op, true);
    const jf = $("jobFoot");
    if (jf) jf.innerHTML = opFootHtml(op);
    const pe = $("jobProgress");
    if (pe) pe.scrollTop = pe.scrollHeight;
  }
  opUpdateClocks();
}
function opUpdateClocks() {
  const op = S.op || opFromStatus();
  if (!op) return;
  const el = opFmtElapsed(opElapsedSec(op));
  document.querySelectorAll("[data-op-elapsed]").forEach((n) => {
    n.textContent = el;
  });
  const eta = opEtaText(op);
  document.querySelectorAll("[data-op-eta]").forEach((n) => {
    n.textContent = eta;
    n.style.display = eta ? "" : "none";
  });
}
function opOpenDetails() {
  const op = S.op || opFromStatus();
  if (!op) return;
  S.jobOverlay = { id: op.id };
  openOverlay(`${modalHead(opTitle(op), opIconName(op))}<div id="jobBody" data-job-id="${esc(String(op.id))}">${opCardHtml(op, true)}</div><div class="modal-foot" id="jobFoot">${opFootHtml(op)}</div>`, "wide");
  overlayOnClose = () => {
    S.jobOverlay = null;
  };
  opRenderAll();
  const pe = $("jobProgress");
  if (pe) pe.scrollTop = pe.scrollHeight;
}
function opDismiss() {
  if (S.op && S.op.running) return;
  S.op = null;
  try {
    setCookie("z0_op", "");
  } catch (e) {}
  opRenderDock();
}
function opAdopt(j, meta) {
  const prev = S.op && S.op.id === j.id ? S.op : {};
  const m = Object.assign({}, prev.meta || {}, meta || {});
  const sameJob = S.op && S.op.id === j.id;
  const confirmed = sameJob && S.op.confirmed != null ? S.op.confirmed : m.confirmed != null ? m.confirmed : prev.confirmed != null ? prev.confirmed : null;
  S.op = {
    id: j.id,
    name: j.name,
    started: j.started,
    ended: j.ended,
    running: !!j.running,
    exit: j.exit == null ? null : j.exit,
    sensitive: !!j.sensitive,
    dry: j.dry === true,
    out: j.out || "",
    err: j.err || "",
    progress: j.progress || "",
    stage: j.stage || (j.running ? "starting" : j.exit === 0 ? "complete" : "failed"),
    percent: j.percent != null ? j.percent : null,
    bonds_total: j.bonds_total != null ? j.bonds_total : prev.bonds_total != null ? prev.bonds_total : null,
    bond_current: j.bond_current != null ? j.bond_current : prev.bond_current != null ? prev.bond_current : null,
    bonds_submitted: j.bonds_submitted != null ? j.bonds_submitted : prev.bonds_submitted != null ? prev.bonds_submitted : null,
    bonds_before: j.bonds_before != null ? j.bonds_before : prev.bonds_before != null ? prev.bonds_before : null,
    refreshed: sameJob && S.op.refreshed != null ? S.op.refreshed : prev.refreshed != null ? prev.refreshed : null,
    bondsRefreshed: sameJob && S.op.bondsRefreshed != null ? S.op.bondsRefreshed : prev.bondsRefreshed != null ? prev.bondsRefreshed : null,
    meta: m,
    confirmed,
  };
  try {
    if (S.op.id != null && !S.op.dry) setCookie("z0_op", String(S.op.id));
  } catch (e) {}
}
function opConfirmedFromBonds(op) {
  const before = num(op && op.bonds_before);
  if (before == null) return null;
  const list = (S.bonds && S.bonds.list) || [];
  const newOnes = list.filter((b) => b.index >= before);
  if (!newOnes.length) return 0;
  return newOnes.filter((b) => b.status && b.status !== "submitted").length;
}
async function refreshWalletIdle(maxMs) {
  const t0 = Date.now();
  try {
    await refreshStatus(false);
  } catch (e) {}
  while (S.status && S.status.wallet && S.status.wallet.busy_job != null && Date.now() - t0 < (maxMs || 5000)) {
    await sleep(250);
    try {
      await refreshStatus(false);
    } catch (e) {}
  }
  return !(S.status && S.status.wallet && S.status.wallet.busy_job != null);
}
async function opFinish(j) {
  if (!S.op || S.op.id !== j.id) return;
  if (S.op.finishStartedFor === j.id) return;
  S.op.finishStartedFor = j.id;
  const meta = S.op.meta || {};
  const ok = j.exit === 0;
  opAdopt(j, meta);
  opRenderAll();
  if (ok) {
    const msg = j.name === "stake" ? (j.dry ? "Stake preview completed" : "Stake submitted — refreshing balances, bonds and transactions…") : j.name === "send" ? "Payment submitted — refreshing balances and transactions…" : opTitle(S.op) + " completed — refreshing wallet data…";
    toast(msg, "ok", 3500);
  } else {
    toast(opTitle(S.op) + " failed — see the operation details", "bad", 5000);
  }
  if (S.walletErr && /wallet operation is running|try again shortly/i.test(S.walletErr)) S.walletErr = null;
  await refreshWalletIdle(6000);
  const ws = walletState();
  let refreshed = false;
  let bondsRefreshed = null;
  if (ws.unlocked && !ws.busy && ws.mode === "full") {
    try {
      const r = await ensureWallet(true);
      refreshed = !!(r && r.ok);
    } catch (e) {}
    if (["stake", "unstake", "withdraw", "recover-bonds", "claim-rewards"].includes(j.name)) {
      try {
        const b = await ensureBonds(true);
        bondsRefreshed = !!(b && b.ok !== false);
      } catch (e) {
        bondsRefreshed = false;
      }
      if (j.name === "stake" && S.op && S.op.id === j.id) {
        const conf = opConfirmedFromBonds(S.op);
        if (conf != null) S.op.confirmed = conf;
      }
    } else if (j.name === "send" || j.name === "consolidate") {
      try {
        const b = await ensureBonds(false);
        bondsRefreshed = !!(b && b.ok !== false);
      } catch (e) {
        bondsRefreshed = false;
      }
    }
    try {
      await ensureHistory(true);
    } catch (e) {}
  }
  if (S.op && S.op.id === j.id) {
    S.op.refreshed = refreshed;
    if (bondsRefreshed != null) S.op.bondsRefreshed = bondsRefreshed;
  }
  try {
    await refreshWalletIdle(4000);
  } catch (e) {}
  renderView(true);
  opRenderAll();
  if (meta.opt && typeof meta.opt.onDone === "function") {
    try {
      meta.opt.onDone(j);
    } catch (e) {}
  }
  const r = S.opWaiters && S.opWaiters[j.id];
  if (r) {
    delete S.opWaiters[j.id];
    try {
      r(j);
    } catch (e) {}
  }
}
async function pollOpNow() {
  if (!S.op || S.op.id == null || S.opPolling) return;
  const id = S.op.id;
  S.opPolling = true;
  S.opLastPoll = Date.now();
  try {
    const j = await postJ("/api/wallet/job", { id });
    if (!j || j.id == null) throw new Error((j && j.error) || "job not found");
    const wasRunning = !!S.op.running;
    const meta = S.op.meta || {};
    if (wasRunning && !j.running) {
      await opFinish(j);
    } else {
      opAdopt(j, meta);
      opRenderAll();
    }
  } catch (e) {
    // Distinguish a genuinely running operation from a stale local state: after a dashboard
    // restart the job table is gone; if /api/status no longer reports busy_job == id, the
    // tracked job is stale and is closed honestly instead of showing an endless spinner.
    try {
      await refreshStatus(false);
      const wl = (S.status && S.status.wallet) || {};
      if (wl.busy_job == null || wl.busy_job !== id) {
        const op = S.op;
        if (op && op.id === id) {
          S.op = Object.assign({}, op, { running: false, exit: null, stage: "failed", stale: true, error: "the dashboard no longer reports this operation as running (it may have finished, or the service restarted)" });
          opRenderAll();
          const r = S.opWaiters[id];
          if (r) {
            delete S.opWaiters[id];
            r({ exit: null, out: "", err: S.op.error });
          }
        }
      }
    } catch (e2) {}
  } finally {
    S.opPolling = false;
  }
}
function opStartLoop() {
  if (S.opLoopTimer) return;
  S.opLoopTimer = setInterval(opTick, 1000);
}
async function opTick() {
  opUpdateClocks();
  const wl = (S.status && S.status.wallet) || {};
  if (!S.op && wl.busy_job != null) {
    // A real operation is running on the server (started in another tab or before a refresh):
    // attach to it and show the same persistent progress card.
    try {
      const j = await postJ("/api/wallet/job", { id: wl.busy_job });
      if (j && j.id != null && j.running && OP_TRACKED_CMDS[j.name]) {
        opAdopt(j, { title: opTitleForName(j.name) });
        opRenderAll();
      }
    } catch (e) {}
    return;
  }
  if (!S.op) return;
  if (S.op.running && !document.hidden && !S.opPolling && Date.now() - S.opLastPoll >= 850) pollOpNow();
}
async function restoreActiveOp() {
  let jobs = [];
  try {
    const list = await getJ("/api/wallet/jobs");
    jobs = (list && list.jobs) || [];
  } catch (e) {}
  const running = jobs.find((j) => j.running);
  const saved = parseInt(getCookie("z0_op") || "", 10);
  let id = null;
  if (running && OP_TRACKED_CMDS[running.name]) id = running.id;
  else if (saved && OP_TRACKED_CMDS[String((jobs.find((j) => j.id === saved) || {}).name || "")]) {
    const f = jobs.find((j) => j.id === saved);
    if (f && opNowSec() - (num(f.ended) || 0) < 900) id = saved;
  }
  if (id == null) {
    opRenderDock();
    return;
  }
  try {
    const j = await postJ("/api/wallet/job", { id });
    if (j && j.id != null && OP_TRACKED_CMDS[j.name]) {
      opAdopt(j, { title: opTitleForName(j.name) });
      opRenderAll();
      if (j.running) {
        S.jobOverlay = { id };
        openOverlay(`${modalHead(opTitle(S.op), opIconName(S.op))}<div id="jobBody" data-job-id="${esc(String(id))}">${opCardHtml(S.op, true)}</div><div class="modal-foot" id="jobFoot">${opFootHtml(S.op)}</div>`, "wide");
        overlayOnClose = () => {
          S.jobOverlay = null;
        };
        opRenderAll();
        const jb0 = $("jobBody");
        if (jb0) jb0.setAttribute("data-job-state", opEffectiveStage(S.op));
      }
    }
  } catch (e) {}
}
async function runTrackedJob(id, payload, opt) {
  opt = opt || {};
  const title = opt.title || opTitleForName(payload.cmd);
  const meta = Object.assign({}, opt.meta || {}, {
    title,
    icon: opt.icon || "wallet",
    hint: opt.hint || "",
    action: opt.action || "",
    download: opt.download || "",
    opt,
  });
  return await new Promise((resolve) => {
    S.opWaiters[id] = resolve;
    (async () => {
      try {
        const j = await postJ("/api/wallet/job", { id });
        if (!j || j.id == null) throw new Error((j && j.error) || "job not found");
        opAdopt(j, meta);
        S.jobOverlay = { id };
        openOverlay(`${modalHead(title, opt.icon || "wallet")}<div id="jobBody" data-job-id="${esc(String(id))}">${opCardHtml(S.op, true)}</div><div class="modal-foot" id="jobFoot">${opFootHtml(S.op)}</div>`, "wide");
        overlayOnClose = () => {
          S.jobOverlay = null;
        };
        opStartLoop();
        opRenderAll();
        const jb0 = $("jobBody");
        if (jb0) jb0.setAttribute("data-job-state", opEffectiveStage(S.op));
        if (!j.running) await opFinish(j);
      } catch (e) {
        delete S.opWaiters[id];
        resolve({ exit: -1, out: "", err: e.message || String(e) });
      }
    })();
  });
}
async function runJob(payload, opt) {
  opt = opt || {};
  let id = null;
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const r = await postJ("/api/wallet/cmd", payload);
      id = r.id;
      break;
    } catch (e) {
      if (attempt === 0 && /reauth required/i.test(e.message || "")) {
        const ok = await reauth("Confirm your wallet passphrase to " + (opt.action || "continue") + ".");
        if (!ok) {
          toast("Passphrase confirmation cancelled — nothing was sent", "info");
          return null;
        }
        continue;
      }
      toast(e.message, "bad");
      S.walletErr = e.message || String(e);
      renderView(false);
      if (opt.onError) opt.onError(e);
      return null;
    }
  }
  if (id == null) return null;
  if (OP_TRACKED_CMDS[payload.cmd] && opt.tracked !== false) return await runTrackedJob(id, payload, opt);
  const title = opt.title || "Wallet operation: " + payload.cmd;
  const t0 = Date.now();
  openOverlay(
    `${modalHead(title, opt.icon || "wallet")}<div id="jobBody"><div class="loading"><span class="spinner"></span>Running the official z0-wallet… <span id="jobEl">0s</span></div>${opt.hint ? `<div class="note">${esc(opt.hint)}</div>` : ""}<pre class="code mt12" id="jobProgress" style="max-height:200px;display:none"></pre></div><div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Close</button></div>`
  );
  overlayOnClose = () => {};
  const onTick = (j) => {
    const el = $("jobEl");
    if (el) el.textContent = Math.floor((Date.now() - t0) / 1000) + "s";
    const pe = $("jobProgress");
    if (pe) {
      const pr = j && j.running ? (j.progress || "") : "";
      if (pr && pr.trim()) {
        pe.style.display = "";
        pe.textContent = pr;
        pe.scrollTop = pe.scrollHeight;
      } else if (!pr) {
        pe.style.display = "none";
      }
    }
  };
  let last = null;
  try {
    last = await pollJob(id, onTick);
  } catch (e) {
    const jb = $("jobBody");
    if (jb) jb.innerHTML = `<div class="banner bad">${icon("alert")}<div class="bn-body"><b>${esc(title)} failed:</b> ${esc(e.message)}</div></div>`;
    return null;
  }
  if (!document.getElementById("overlay") || !$("overlay").innerHTML) return last; // user closed the dialog
  const ok = last.exit === 0;
  let body = "";
  if (!ok) {
    const exitTxt = last.exit == null ? "no exit code" : "exit " + last.exit;
    const reason = String((last.err && last.err.trim()) || (last.out && last.out.trim()) || "no output").trim();
    const tail = reason.length > 900 ? reason.slice(reason.length - 900) : reason;
    body += `<div class="banner bad">${icon("alert")}<div class="bn-body"><b>${esc(title)} failed (${esc(exitTxt)})</b><div class="note mt8" style="white-space:pre-wrap">${esc(tail)}</div></div></div>`;
  }
  if (last.out) body += `<pre class="code tall" id="jobOut">${esc(last.out)}</pre>`;
  if (last.err && last.err.trim()) body += `<div class="banner ${ok ? "info" : "bad"}" style="margin-top:8px">${icon(ok ? "info" : "alert")}<div class="bn-body">${esc(last.err)}</div></div>`;
  if (last.sensitive) body += `<div class="banner warn" style="margin-top:8px">${icon("shield")}<div class="bn-body">This sensitive output is shown once and then cleared from the dashboard. Write it down or save it now. Use <b>Copy securely</b> — it clears the clipboard after 45 seconds.</div></div>`;
  let btns = `<button class="btn btn-ghost" onclick="closeOverlay()">Close</button>`;
  if (last.sensitive) {
    // Sensitive output: no generic Copy and no Download; only the secure clipboard helper.
    if (last.out) btns = `<button class="btn btn-soft" onclick="copySensitiveText((document.getElementById('jobOut')||{textContent:''}).textContent, ${JSON.stringify(title).replace(/"/g, "&quot;")}, this)">${icon("shield-plain")}Copy securely</button>` + btns;
  } else {
    if (last.out) btns = `<button class="btn btn-soft" onclick="copyText((document.getElementById('jobOut')||{textContent:''}).textContent)">${icon("copy")}Copy</button>` + btns;
    if (opt.download && last.out) btns = `<button class="btn btn-blue" onclick="download(${JSON.stringify(opt.download).replace(/"/g, "&quot;")}, (document.getElementById('jobOut')||{textContent:''}).textContent)">${icon("download")}Download</button>` + btns;
  }
  openOverlay(`${modalHead(title + (ok ? " · complete" : " · failed"), ok ? "check-circle" : "alert")}<div id="jobBody">${body}</div><div class="modal-foot">${btns}</div>`, undefined, last.sensitive === true);
  overlayOnClose = null;
  if (opt.onDone) opt.onDone(last);
  return last;
}

/* ------------------------------------------------------------------------------------------------
   8. Data layer: status poll, node RPC extras, wallet RPC, history, bonds, address book
   ------------------------------------------------------------------------------------------------ */
function walletState() {
  const wl = (S.status && S.status.wallet) || {};
  const mode = wl.mode || "voting-only";
  return {
    wl,
    mode,
    exists: !!wl.wallet_exists,
    unlocked: !!wl.unlocked,
    staking: !!wl.daemon_running,
    starting: !!wl.daemon_starting,
    stakingLocked: !!wl.staking_locked || (!!wl.daemon_running && !wl.unlocked),
    watchOnly: wl.watch_only === true || mode === "external",
    busy: wl.busy_job != null,
    busyId: wl.busy_job != null ? wl.busy_job : null,
    busyName: wl.busy_name || "",
    busyStage: wl.busy_stage || "",
    busySince: wl.busy_since != null ? wl.busy_since : null,
    busyProgress: wl.busy_progress || "",
    daemonPaused: wl.daemon_paused === true,
    rpc: !!wl.rpc_running,
    restorePending: wl.restore_pending === true || (!!S.perm && S.perm.restore_pending === true),
  };
}
/* While the staking daemon is temporarily paused for a wallet signing job it is neither running
   nor manually stopped; show that state instead of "Stopped". */
function daemonStatusLabel(ws) {
  if (ws && ws.daemonPaused) return "Paused — wallet operation in progress";
  if (ws && ws.starting) return "Starting…";
  return ws && ws.staking ? "Running" : "Stopped";
}
function walletSyncInfo(ws) {
  const wl = (ws && ws.wl) || {};
  const s = wl.sync && typeof wl.sync === "object" ? wl.sync : {};
  const nn = (v) => (typeof v === "number" && isFinite(v) ? v : null);
  const ok = nn(s.last_ok_unix);
  const synced = nn(s.synced_unix);
  const lastOk = ok != null ? ok : synced != null && synced > 0 ? synced : null;
  // v3.2.0: when read-only live balances are enabled the lock alone no longer makes the balance
  // cached — the watch snapshot's own balance_state decides (live / stale / cached / unavailable).
  // With monitoring off the original rule (locked => cached) is preserved unchanged.
  const w = S.watch && typeof S.watch === "object" ? S.watch : null;
  const wOn = !!(w && w.watch === true);
  const wState = wOn ? String(w.balance_state || "").toLowerCase() : "";
  const cached = wOn ? wState === "cached" || wState === "stale" : s.balance_cached === true || (!!ws && ws.exists && !ws.unlocked);
  return {
    has: !!(wl.sync && typeof wl.sync === "object"),
    error: s.sync_error ? String(s.sync_error).trim() : "",
    errorActive: s.error_active === true,
    errorAt: nn(s.error_unix),
    errorAge: nn(s.error_age_secs),
    synced,
    lastOk,
    checkedAt: nn(s.checked_at),
    height: nn(s.height),
    nodeHeight: nn(s.node_height),
    lagBlocks: nn(s.lag_blocks),
    balanceHeight: nn(s.balance_height),
    stale: s.balance_stale === true,
    staleReason: s.stale_reason ? String(s.stale_reason) : "",
    cached,
    watch: wOn,
    watchState: wState,
    nodeSyncState: s.node_sync_state ? String(s.node_sync_state) : null,
  };
}
/* WP2 C1 (D1): the trailing explanation of the wallet "Chain: <state>" row. Only the states in
   which new blocks really are arriving say so; every other state says what is wrong and that the
   wallet scan may lag behind the chain tip. */
function walletChainTail(state) {
  switch (state) {
    case "catching_up":
    case "starting":
      return "new blocks are still arriving.";
    case "no_peers":
      return "waiting for peers — the wallet scan may lag behind the chain tip.";
    case "offline":
      return "the node is offline — the wallet scan may lag behind the chain tip.";
    case "paused":
      return "low-storage stop active — the wallet scan may lag behind the chain tip.";
    case "stalled":
      return "no new block height for 15 minutes — the wallet scan may lag behind the chain tip.";
    case "unknown":
      return "chain state unknown — the wallet scan may lag behind the chain tip.";
    case "replaying":
      return "the node is replaying its stored chain — new blocks resume when it finishes.";
    default:
      return "the wallet scan may lag behind the chain tip.";
  }
}
/* Wallet sync status: the node RPC's sync_error, the last successful sync and whether the
   displayed balance is stale — shown on the Overview and Wallet tabs. An error reported while
   the wallet is unlocked and serving is present tense; an error kept after locking is history. */
function walletSyncBanner(ws) {
  if (!ws || !ws.exists || ws.mode === "voting-only") return "";
  // v3.2.0: with live balances while locked enabled, the read-only watch snapshot decides the
  // state (Live green / catching-up or stale yellow / failed or disconnected red / cached yellow)
  // instead of inferring "cached" from the spending lock. Monitoring off keeps the original path.
  const w = typeof watchStatus === "function" ? watchStatus() : S.watch && typeof S.watch === "object" ? S.watch : null;
  if (w && w.watch === true && typeof watchSyncBannerHtml === "function") return watchSyncBannerHtml(ws, w);
  const y = walletSyncInfo(ws);
  const lastHeight = y.height != null ? y.height : y.balanceHeight;
  const lastTxt = y.lastOk ? fmtAgo(y.lastOk) + " (" + fmtDateTime(y.lastOk) + ")" : "never";
  const errAgo = y.errorAt != null ? fmtAgo(y.errorAt) : y.errorAge != null ? fmtAgo(Date.now() / 1000 - y.errorAge) : "";
  if (y.error && y.errorActive) {
    return `<div class="banner bad mt12" id="walletSyncBanner" data-sync="error">${icon("alert")}<div class="bn-body"><b>Wallet synchronization error.</b> <span id="walletSyncError">${esc(y.error)}</span><div class="note mt8">${errAgo ? "First/last reported " + esc(errAgo) + ". " : ""}Last successful wallet scan: <b id="walletLastSync">${esc(lastTxt)}</b>${lastHeight != null ? " (wallet height " + fmtN(lastHeight) + ")" : ""} · <b id="balanceStaleFlag">Balance is stale</b>${y.balanceHeight != null ? " (last updated at wallet height " + fmtN(y.balanceHeight) + ")" : ""}${y.nodeHeight != null ? " · node height " + fmtN(y.nodeHeight) : ""}. Incoming payments may be missing until sync succeeds.</div></div></div>`;
  }
  if (y.error) {
    const again = !ws.unlocked ? "Unlock to check again." : !ws.rpc ? "The hot wallet service is not running — refresh the wallet to restart it and check again." : "The wallet service has not reported a new scan since this error.";
    return `<div class="banner warn mt12" id="walletSyncBanner" data-sync="error-history">${icon("alert")}<div class="bn-body"><b>Last wallet sync attempt failed${errAgo ? " " + esc(errAgo) : ""} (while the wallet was unlocked).</b> <span id="walletSyncError">${esc(y.error)}</span><div class="note mt8">${again} Last successful wallet scan: <b id="walletLastSync">${esc(lastTxt)}</b>${lastHeight != null ? " (wallet height " + fmtN(lastHeight) + ")" : ""}${y.nodeHeight != null ? " · node height " + fmtN(y.nodeHeight) : ""}.</div></div></div>`;
  }
  if (y.stale) {
    return `<div class="banner warn mt12" id="walletSyncBanner" data-sync="stale">${icon("alert")}<div class="bn-body"><b>Wallet balance is stale.</b> <span id="walletSyncError">${esc(y.staleReason || "wallet sync is delayed")}</span><div class="note mt8">Last successful wallet scan: <b id="walletLastSync">${esc(lastTxt)}</b>${y.height != null ? " · wallet height " + fmtN(y.height) : ""}${y.nodeHeight != null ? " · node height " + fmtN(y.nodeHeight) : ""}. Balance may not include recent payments.</div></div></div>`;
  }
  if (ws.unlocked && ws.rpc) {
    if (y.synced != null && y.synced > 0) {
      // WP2 C1 (D1): the wallet scan succeeded but the node is not synced: say so, with the
      // chain state and a state-specific trailing explanation, instead of claiming the wallet
      // is synced. Only catching_up/starting may say new blocks are still arriving.
      if (y.nodeSyncState && y.nodeSyncState !== "synced") {
        return `<div class="rowf mt8" id="walletSyncStatus" data-sync="catching-up" data-chain-state="${esc(y.nodeSyncState)}"><span class="chip warn">${icon("check")}Wallet scan OK</span><span class="note">Last successful wallet scan <b id="walletLastSync">${esc(lastTxt)}</b>${lastHeight != null ? " · wallet height " + fmtN(lastHeight) : ""}${y.nodeHeight != null ? " / node " + fmtN(y.nodeHeight) : ""} · Chain: ${esc(syncLabel(y.nodeSyncState))} — ${walletChainTail(y.nodeSyncState)}</span></div>`;
      }
      return `<div class="rowf mt8" id="walletSyncStatus" data-sync="ok"><span class="chip ok">${icon("check")}Wallet synced</span><span class="note">Last successful wallet scan <b id="walletLastSync">${esc(lastTxt)}</b>${lastHeight != null ? " · wallet height " + fmtN(lastHeight) : ""}${y.nodeHeight != null ? " / node " + fmtN(y.nodeHeight) : ""}${y.balanceHeight != null ? " · balance at height " + fmtN(y.balanceHeight) : ""}</span></div>`;
    }
    return `<div class="rowf mt8" id="walletSyncStatus" data-sync="checking"><span class="chip neutral">${icon("refresh")}Checking sync…</span><span class="note">Waiting for the first successful wallet scan this session. Last successful wallet scan <b id="walletLastSync">${esc(lastTxt)}</b>${lastHeight != null ? " · wallet height " + fmtN(lastHeight) : ""}${y.nodeHeight != null ? " / node " + fmtN(y.nodeHeight) : ""}</span></div>`;
  }
  return `<div class="rowf mt8" id="walletSyncStatus" data-sync="cached"><span class="chip neutral">${icon("lock")}Cached balance</span><span class="note">Last successful wallet scan <b id="walletLastSync">${esc(lastTxt)}</b>${y.balanceHeight != null ? " · cached snapshot at height " + fmtN(y.balanceHeight) : ""}${y.height != null ? " · wallet height " + fmtN(y.height) : ""}</span></div>`;
}
function balanceStaleChip(ws) {
  // v3.2.0: with live balances while locked enabled the watch snapshot's state is authoritative.
  const w = typeof watchStatus === "function" ? watchStatus() : S.watch && typeof S.watch === "object" ? S.watch : null;
  if (w && w.watch === true) {
    const st = String(w.balance_state || "").toLowerCase();
    return st === "stale" ? `<span class="chip warn" id="balanceStaleChip" style="margin-left:4px">stale</span>` : "";
  }
  return walletSyncInfo(ws).stale ? `<span class="chip bad" id="balanceStaleChip" style="margin-left:4px">stale</span>` : "";
}
function overlayOpen() {
  const o = $("overlay");
  return !!(o && o.firstElementChild);
}
function proverInfo(ws) {
  const wl = (ws && ws.wl) || {};
  const pa2Ready = wl.prover_pa2_ready === true || wl.prover_pa2 === true;
  const sa2Ready = wl.prover_sa2_ready === true || wl.prover_sa2 === true;
  const active = (s) => (s && typeof s === "object" && s.suite != null ? "suite " + s.suite + " " + (s.kind || "") : "no active suite reported by the node");
  return {
    pa2Ready,
    sa2Ready,
    pa2Bin: wl.prover_pa2_bin === true || (wl.prover_pa2_bin == null && pa2Ready),
    pa2Keys: wl.prover_pa2_keys === true || (wl.prover_pa2_keys == null && pa2Ready),
    sa2Bin: wl.prover_sa2_bin === true || (wl.prover_sa2_bin == null && sa2Ready),
    sa2Keys: wl.prover_sa2_keys === true || (wl.prover_sa2_keys == null && sa2Ready),
    pa2KeysDir: wl.prover_pa2_keys_dir || wl.prover_key_dir || "",
    sa2KeysDir: wl.prover_sa2_keys_dir || "",
    pa2Active: active(wl.node_pa2_active),
    sa2Active: active(wl.node_sa2_active),
    pa2Detail: wl.prover_pa2_detail || (pa2Ready ? "payment prover ready" : "payment prover not ready — sending cannot be confirmed"),
    sa2Detail: wl.prover_sa2_detail || (sa2Ready ? "staking prover ready" : "staking prover not ready — staking cannot be confirmed"),
  };
}
function proverReadinessHtml(ws) {
  if (!ws || !ws.exists || ws.mode === "voting-only") return "";
  const y = proverInfo(ws);
  const chip = (ok) => (ok ? `<span class="chip ok">${icon("check")}Ready</span>` : `<span class="chip bad">${icon("alert")}Not ready</span>`);
  return `<div class="card mt16" id="proverReadiness"><div class="card-h"><div class="card-ic blue">${icon("terminal")}</div><h2>Prover Readiness</h2></div>
    <div class="rows tight">
      ${krow("Payment prover (send)", `${chip(y.pa2Ready)} <span class="note">${esc(y.pa2Detail)}</span><div class="note">pa2-prover binary: ${y.pa2Bin ? "present" : "missing"} · keys: ${y.pa2Keys ? "present" : "missing"}${y.pa2KeysDir ? " (" + esc(y.pa2KeysDir) + ")" : ""} · node active: ${esc(y.pa2Active)}</div>`)}
      ${krow("Staking prover (stake)", `${chip(y.sa2Ready)} <span class="note">${esc(y.sa2Detail)}</span><div class="note">sa2-prover binary: ${y.sa2Bin ? "present" : "missing"} · keys: ${y.sa2Keys ? "present" : "missing"}${y.sa2KeysDir ? " (" + esc(y.sa2KeysDir) + ")" : ""} · node active: ${esc(y.sa2Active)}</div>`)}
    </div>
    <div class="note mt8">${y.pa2Ready && y.sa2Ready ? "Both provers are configured. Payments and bonds are only sent after Preview (dry run) and manual confirmation." : "A missing prover blocks the matching operation; Preview explains the failure and Confirm stays disabled."}</div></div>`;
}
/* WP3 F021: bond status from the leading label of the z0-wallet `bonds` state text (the CLI
   prints exactly: submitted, pending activation, active, unlocking, exitable, exiting, exited,
   slashed, ejected (unstake to get the coins back); open bonds may read "unstake requested",
   and a submitted exit appends " (exit from epoch N, height H)"). The previous substring tests
   turned exitable/exited into "unbonding" ("exited" contains "exit"), left "unstake requested"
   as "active" and showed ejected bonds as "Slashed". Ordered leading-word matches; anything
   unrecognised is "unknown" (never silently "active"). */
function classifyBondStatus(state) {
  const s = String(state == null ? "" : state).trim().toLowerCase();
  if (/^ejected\b/.test(s)) return "ejected";
  if (/^slashed\b/.test(s)) return "slashed";
  if (/^exited\b/.test(s)) return "exited";
  if (/^exitable\b/.test(s)) return "exitable";
  if (/^exiting\b/.test(s)) return "unbonding";
  if (/^unlocking\b/.test(s)) return "unbonding";
  if (/^unstake requested\b/.test(s)) return "unstake_requested";
  if (/^pending activation\b/.test(s)) return "pending";
  if (/^submitted\b/.test(s)) return "submitted";
  if (/^active\b/.test(s)) return "active";
  return "unknown";
}
/* WP3 F021: one label / tone / style table for bond rows and cards. Exitable and exited are
   their own states (the owner is told to withdraw); an unbond request that is submitted but
   not mined yet is its own state (not Active, no Unbond button); ejected is not Slashed and
   keeps the Unbond action (the CLI: "ejected (unstake to get the coins back)"). */
const BOND_STATUS_META = {
  active: { label: "Active", tone: "ok", lr: "" },
  pending: { label: "Pending activation", tone: "warn", lr: "amber" },
  submitted: { label: "Submitted", tone: "warn", lr: "amber" },
  unbonding: { label: "Unbonding", tone: "violet", lr: "violet" },
  exitable: { label: "Exitable — ready to withdraw", tone: "violet", lr: "violet" },
  exited: { label: "Exited", tone: "neutral", lr: "neutral" },
  unstake_requested: { label: "Unbond request submitted", tone: "warn", lr: "amber" },
  ejected: { label: "Ejected", tone: "bad", lr: "red" },
  slashed: { label: "Slashed", tone: "bad", lr: "red" },
  unknown: { label: "Unknown state", tone: "neutral", lr: "neutral" },
};
function bondMeta(b) {
  return BOND_STATUS_META[(b && b.status) || "unknown"] || BOND_STATUS_META.unknown;
}
function bondStatusTail(st) {
  return st === "unbonding"
    ? "in exit wait"
    : st === "exitable"
      ? "ready — withdraw below"
      : st === "exited"
        ? "exited — withdraw below"
        : st === "unstake_requested"
          ? "waiting for the unbond to be mined"
          : st === "ejected"
            ? "unstake to get the coins back"
            : st === "slashed"
              ? "forfeited"
              : "unlock to unbond";
}
function parseBonds(text) {
  if (!text) return null;
  const out = { count: 0, list: [], total: 0, active: 0, pending: 0, unbonding: 0, exitable: 0, exited: 0, unstakeRequested: 0, ejected: 0, slashed: 0, other: 0, claimed: 0, claims: 0, missed: 0, header: null, raw: text, height: null, epoch: null, estSum: 0, queueCount: 0, queueText: "", queueLine: "", queue: [], valid: false, empty: false };
  const hre = /height\s+(\d+)\s+epoch\s+(\d+);\s+window\s+(\d+)\.\.(\d+)\s+\((open|not open yet)\);\s+eligible weight\s+([\d,\.]+)\s+Z0/;
  for (const line of String(text).split("\n")) {
    let m = line.match(hre);
    if (m) {
      out.header = { height: +m[1], epoch: +m[2], winFirst: +m[3], winLast: +m[4], winOpen: m[5] === "open", eligible: parseZ0(m[6]) };
      out.height = out.header.height;
      out.epoch = out.header.epoch;
      continue;
    }
    // Unfinished stake queue (`pending stake queue: N bond(s) not created yet: 2 x 100.00000000 Z0`):
    // listed apart from the bonds; it does not count as a bond or a bonded amount.
    m = line.match(/^pending stake queue:\s+(\d+)\s+bond\(s\)(?:\s+not created yet)?:\s*(.*)$/);
    if (m) {
      out.queueCount = +m[1];
      out.queueText = m[2].trim();
      out.queueLine = line.trim();
      out.queue = [];
      const qre = /(\d+)\s*x\s*([0-9.]+)\s*Z0/g;
      let g;
      while ((g = qre.exec(out.queueText))) {
        const n = Math.min(64, +g[1]);
        const a = parseFloat(g[2]);
        if (isFinite(a) && n > 0) for (let i = 0; i < n; i++) out.queue.push(a);
      }
      continue;
    }
    m = line.match(/^#\s*(\d+)\s+([\d,\.]+)\s+Z0\s+(open|term)\b(.*)$/);
    if (!m) continue;
    const idx = +m[1];
    const denom = parseZ0(m[2]);
    const kind = m[3];
    const rest = m[4];
    const c = rest.match(/claims\s+(\d+)\s+\(([\d,\.]+)\s+Z0\)\s+missed\s+(\d+)(?:\s+~([\d,\.]+)\s*Z0\/epoch)?/);
    let activation = null;
    let term = null;
    let state = "";
    let mm;
    if (kind === "open") {
      mm = rest.match(/from epoch\s+(\d+)\s+(.*?)\s+claims/);
      if (mm) {
        activation = +mm[1];
        state = mm[2].trim();
      }
    } else {
      // The line regex above consumed the "term" keyword: for fixed-term bonds `rest` starts
      // with the term length (e.g. "   4  epochs 16..19  exit from 20  active  claims ...").
      // WP3 F021: this used to require a second literal "term", so term bonds never parsed
      // (their state stayed empty and they fell through to the default "active").
      mm = rest.match(/^\s*(\d+)\s+epochs\s+(\d+)\.\.(\d+)\s+exit from\s+(\d+)\s+(.*?)\s+claims/);
      if (mm) {
        term = +mm[1];
        activation = +mm[2];
        state = mm[5].trim();
      }
    }
    // WP3 F021: classify from the leading status label the CLI prints (see classifyBondStatus).
    const status = classifyBondStatus(state);
    const b = {
      index: idx,
      denom,
      open: kind === "open",
      term,
      activation,
      state,
      status,
      claims: c ? +c[1] : 0,
      claimed: c ? parseZ0(c[2]) : 0,
      missed: c ? +c[3] : 0,
      est: c && c[4] ? parseZ0(c[4]) : null,
      raw: line.trim(),
    };
    out.list.push(b);
    out.count++;
    out.total += denom;
    if (status === "active") out.active += denom;
    else if (status === "pending" || status === "submitted") out.pending += denom;
    else if (status === "unbonding") out.unbonding += denom;
    else if (status === "exitable") out.exitable += denom;
    else if (status === "exited") out.exited += denom;
    else if (status === "unstake_requested") out.unstakeRequested += denom;
    else if (status === "ejected") out.ejected += denom;
    else if (status === "slashed") out.slashed += denom;
    else out.other += denom;
    out.claimed += b.claimed;
    out.claims += b.claims;
    out.missed += b.missed;
    if (b.est) out.estSum += b.est;
  }
  // A real `z0-wallet bonds` output always carries the header line (`height N epoch E; window
  // ...; eligible weight ... Z0`), or a bond / pending-queue line, or `no bonds`. Anything else
  // is not a bond list: `valid` lets a valid EMPTY list (0 bonds, 0 queued) replace an older
  // queue-only S.bonds so the Unfinished stake banner clears when the queue is emptied.
  out.valid = !!(out.header || out.count || out.queueCount || /^\s*no bonds\s*$/m.test(String(text)));
  // WP3 F074: a valid list with zero bonds is the "No bonds yet" state (stored in S.bonds like
  // any other list, so the CLI is not re-run on every tab load just because the count is 0).
  out.empty = !!(out.valid && out.count === 0);
  return out;
}
async function ensureBonds(force) {
  if (S.bondsLoading) return { ok: false, skipped: "busy" };
  const ws = walletState();
  const now = Date.now() / 1000;
  let result = { ok: false, error: "bond list not refreshed" };
  // 1) cached list (survives locked / restricted staking mode)
  if (!S.bonds || force) {
    try {
      const c = await getJ("/api/wallet/bonds");
      if (c && c.out) {
        const parsed = parseBonds(c.out);
        if (parsed && parsed.valid) {
          S.bonds = parsed;
          S.bondsAt = num(c.at) || 0;
          S.bondsSource = "cache";
          result = { ok: true, skipped: "cache" };
        }
      }
    } catch (e) {}
  } else if (S.bonds) {
    result = { ok: true, skipped: "fresh" };
  }
  // 2) live refresh through the official CLI while spending is unlocked. Automatic refreshes
  // pause while a dialog is open, a wallet read is in flight, or automatic attestations run
  // (the cached list stays visible; Refresh bonds / user actions still run on demand).
  const stale = !S.bonds || (S.bondsAt && now - S.bondsAt > 45);
  const autoOk = !ws.staking && !ws.daemonPaused && !overlayOpen() && !S.walletBusy && !(S.op && S.op.running);
  const canCli = ws.unlocked && ws.mode === "full" && !ws.busy && !ws.daemonPaused && (force || autoOk);
  if (canCli && (force || stale)) {
    S.bondsLoading = true;
    S.bondsErr = null;
    try {
      const j = await quietJob({ cmd: "bonds", args: {} });
      if (j && j.exit === 0 && j.out) {
        const parsed = parseBonds(j.out);
        if (parsed && parsed.valid) {
          S.bonds = parsed;
          S.bondsAt = now;
          S.bondsSource = "live";
          result = { ok: true };
        } else {
          result = { ok: false, error: "bond output could not be parsed" };
        }
      } else if (j && j.exit !== 0) {
        S.bondsErr = j.err || j.out || "Bond lookup failed";
        result = { ok: false, skipped: "error", error: S.bondsErr };
      } else {
        result = { ok: false, error: "bond lookup did not answer" };
      }
    } finally {
      S.bondsLoading = false;
    }
  }
  renderView(false);
  return result;
}
async function ensureNodeData(force) {
  const now = Date.now();
  const stale = (at) => force || !at || now - at > 15000;
  try {
    if (stale(S.node.stakeAt)) {
      const r = await nodeRpc("getstakinginfo", {});
      if (r) {
        S.node.stake = r;
        S.node.stakeAt = now;
      }
    }
    if (stale(S.node.finalityAt)) {
      const r = await nodeRpc("getfinality", {});
      if (r) {
        S.node.finality = r;
        S.node.finalityAt = now;
      }
    }
    if (stale(S.node.votekeysAt)) {
      try {
        const r = await nodeRpc("getvotekeys", {});
        if (r) {
          S.node.votekeys = r;
          S.node.votekeysAt = now;
        }
      } catch (e) {}
    }
  } catch (e) {}
  renderView(false);
}
async function ensureHistory(force) {
  if (S.historyLoading) return;
  if (!force && S.history && Date.now() - S.historyAt < 60000) return;
  S.historyLoading = true;
  try {
    S.history = await getJ("/api/history?hours=24");
    S.historyAt = Date.now();
  } catch (e) {
  } finally {
    S.historyLoading = false;
  }
  renderView(false);
}
async function ensureWallet(force) {
  const ws = walletState();
  if (ws.mode === "voting-only" || !ws.exists) return { ok: false, skipped: "not available" };
  if (!ws.unlocked) return { ok: false, skipped: "locked" };
  if (ws.starting) return { ok: false, skipped: "starting" };
  // A CLI operation owns the wallet (RPC paused / busy flag set): do not call the wallet RPC and
  // do not turn the normal busy state into red errors; the progress card shows the operation.
  if (ws.busy || (S.op && S.op.running)) {
    if (S.walletErr && /wallet operation is running|try again shortly/i.test(S.walletErr)) S.walletErr = null;
    return { ok: false, skipped: "busy" };
  }
  if (S.walletBusy) return S.walletBusy;
  if (!force && S.walletAt && Date.now() - S.walletAt < 18000) return { ok: false, skipped: "throttled" };
  S.walletBusy = (async () => {
    let result = { ok: false, error: "wallet did not answer" };
    try {
      try {
        S.extra.height = await walletRpc("get_height", {});
      } catch (e) {}
      const bal = await walletRpc("get_balance");
      if (!bal) throw new Error("wallet did not return a balance");
      S.extra.balance = bal;
      try {
        S.extra.addr = await walletRpc("get_address", {});
      } catch (e) {}
      try {
        S.extra.addrs = await walletRpc("list_addresses", {});
      } catch (e) {}
      try {
        S.extra.transfers = await walletRpc("get_transfers", { in: true, out: true });
      } catch (e) {}
      try {
        S.extra.reward = await walletRpc("get_reward_account", {});
      } catch (e) {}
      S.walletErr = null;
      S.walletAt = Date.now();
      result = { ok: true };
    } catch (e) {
      const msg = e.message || String(e);
      if (/wallet is locked/i.test(msg)) {
        // Auto-locked mid-poll: the server confirmed the lock. Drop the live cache and reconcile
        // with the server state; this is not an error.
        S.extra = {};
        S.walletAt = 0;
        S.walletErr = null;
        result = { ok: false, skipped: "locked", error: msg };
        refreshStatus(true);
      } else if (/wallet operation is running|try again shortly/i.test(msg)) {
        result = { ok: false, skipped: "busy", error: msg };
      } else {
        S.walletErr = msg;
        result = { ok: false, error: msg };
      }
    } finally {
      S.walletBusy = null;
    }
    renderView(false);
    return result;
  })();
  return S.walletBusy;
}
async function ensureAddrBook(force) {
  if (!force && S.addrBook && Date.now() - S.addrBookAt < 30000) return;
  try {
    const j = await getJ("/api/addressbook");
    S.addrBook = (j && j.contacts) || [];
    S.addrBookAt = Date.now();
  } catch (e) {
    if (!S.addrBook) S.addrBook = [];
  }
}
async function loadLogs(force) {
  if (S.logs.loading) return;
  if (!force && S.logs.data && Date.now() - S.logs.at < 8000) return;
  S.logs.loading = true;
  try {
    const lim = 250;
    const q = "file=" + encodeURIComponent(S.logs.file) + "&q=" + encodeURIComponent(S.logs.q || "") + "&level=" + encodeURIComponent(S.logs.level || "all") + "&limit=" + lim;
    S.logs.data = await getJ("/api/logs?" + q);
    S.logs.at = Date.now();
  } catch (e) {
    S.logs.data = { error: e.message, lines: [], files: [] };
  } finally {
    S.logs.loading = false;
  }
  renderLogViewer();
}
function loadTabData(tab) {
  try {
    if (tab === "overview") {
      ensureNodeData();
      ensureWallet();
      ensureBonds();
      ensureHistory();
    } else if (tab === "wallet") {
      ensureNodeData();
      ensureWallet();
      ensureBonds();
      ensureAddrBook();
    } else if (tab === "staking") {
      ensureNodeData(true);
      ensureBonds();
      ensureWallet();
    } else if (tab === "rewards") {
      ensureNodeData(true);
      ensureWallet(true);
    } else if (tab === "mining") {
      ensureWallet();
      ensureHistory();
    } else if (tab === "node") {
      ensureHistory();
      if ((S.sub.node || "node") === "updates") ensureAppUpdate();
    } else if (tab === "system") {
      ensureHistory();
      if (S.sub.system === "diagnostics") loadLogs(true);
    } else if (tab === "settings") {
      const sub = S.sub.settings || "wallet";
      if (sub === "access") ensureAccessData();
      else if (sub === "updates") ensureAppUpdate();
    }
  } catch (e) {}
}

/* ------------------------------------------------------------------------------------------------
   9. Rewards / transfers helpers
   ------------------------------------------------------------------------------------------------ */
function epochBlocks() {
  return num(S.node.stake && S.node.stake.epoch_blocks) || num(S.status && S.status.wallet && S.status.wallet.epoch_blocks) || null;
}
function rewardMaturity() {
  return num(S.node.stake && S.node.stake.reward_maturity) || num(S.extra.reward && S.extra.reward.maturity_blocks) || null;
}
function rewardsData() {
  const tr = (S.extra.transfers && S.extra.transfers.transfers) || [];
  const hasTransfers = !!(S.extra.transfers && Array.isArray(S.extra.transfers.transfers));
  const eb = epochBlocks();
  const mat = rewardMaturity();
  const bal = S.extra.balance || (walletState().wl && walletState().wl.balance) || null;
  const tip = num(S.extra.transfers && S.extra.transfers.height, num(bal && bal.height, num(S.status && S.status.node && S.status.node.height, 0)));
  const m = (t) => {
    const h = num(t.height);
    const confirmations = num(t.confirmations, 0);
    const maturity = mat || 0;
    const matured = h != null && maturity > 0 && h + maturity <= tip;
    const progress = h != null && maturity > 0 ? clamp((tip - h) / maturity, 0, 1) : 0;
    return Object.assign({}, t, {
      epoch: h != null && eb ? Math.floor(h / eb) : null,
      matured,
      maturity,
      progress,
      blocksToMature: h != null && maturity > 0 ? Math.max(0, h + maturity - tip) : null,
    });
  };
  const staking = tr.filter((t) => t.type === "in" && t.kind === "staking").map(m);
  const miner = tr.filter((t) => t.type === "in" && (t.kind === "miner" || t.kind === "mining")).map(m);
  const totalStaking = staking.reduce((a, t) => a + (num(t.amount) || 0), 0);
  const totalMiner = miner.reduce((a, t) => a + (num(t.amount) || 0), 0);
  const immatureStaking = staking.filter((t) => !t.matured).reduce((a, t) => a + (num(t.amount) || 0), 0);
  const matureStaking = staking.filter((t) => t.matured).reduce((a, t) => a + (num(t.amount) || 0), 0);
  const byMap = new Map();
  for (const t of staking) {
    const k = t.epoch == null ? "?" : t.epoch;
    if (!byMap.has(k)) byMap.set(k, { epoch: k, value: 0, count: 0 });
    const e = byMap.get(k);
    e.value += num(t.amount) || 0;
    e.count++;
  }
  const byEpoch = Array.from(byMap.values()).sort((a, b) => (a.epoch === "?" ? -1 : b.epoch === "?" ? 1 : a.epoch - b.epoch));
  const byRole = bal && bal.by_role ? bal.by_role : null;
  const recordedFromBalance = byRole ? num(byRole.staking) : null;
  return {
    hasTransfers,
    staking: staking.slice().sort((a, b) => (b.height || 0) - (a.height || 0)),
    miner: miner.slice().sort((a, b) => (b.height || 0) - (a.height || 0)),
    totalStaking,
    totalMiner,
    immatureStaking,
    matureStaking,
    byEpoch,
    tip,
    maturity: mat,
    epochBlocks: eb,
    recorded: hasTransfers ? totalStaking : recordedFromBalance,
    recordedNoteCount: hasTransfers ? staking.length : null,
    minerImmature: miner.filter((t) => !t.matured).reduce((a, t) => a + (num(t.amount) || 0), 0),
  };
}
function txMeta(t) {
  const isIn = t.type === "in";
  const kind = t.kind || "payment";
  const stakeOut = !isIn && /stake/i.test(String(t.label || ""));
  let title = isIn ? "Received" : "Sent";
  let sub = "Payment";
  let ic = isIn ? "arrow-down-left" : "send";
  let tone = isIn ? "em" : "blue";
  let cls = isIn ? "in" : "out";
  let sign = isIn ? "+" : "−";
  if (isIn && kind === "staking") {
    title = "Staking Reward";
    sub = "Attestation claim" + (t.epoch != null ? " · epoch " + t.epoch : "");
    ic = "gift";
    tone = "violet";
  } else if (isIn && (kind === "miner" || kind === "mining")) {
    title = "Mining Reward";
    sub = "Pool reward note";
    ic = "hammer";
    tone = "amber";
  } else if (stakeOut) {
    title = "Stake Bond";
    sub = t.label ? String(t.label) : "Bond creation";
    ic = "layers";
    tone = "blue";
  } else if (!isIn && t.label) {
    sub = String(t.label);
    if ((t.label === "self" || t.label === "Self") && !t.amount) sub = "Self transfer (fee only)";
  }
  const status = t.final ? "final" : t.safe ? "safe" : "confirming";
  const statusLabel = t.final ? "Final" : t.safe ? "Confirmed" : "Confirming";
  const toneS = t.final || t.safe ? "ok" : "warn";
  return {
    title,
    sub,
    ic,
    tone,
    cls,
    sign,
    status,
    statusLabel,
    toneS,
    amountText: (t.amount ? fmtAmt(t.amount, 6) : "0") + " Z0",
    iconTone: tone === "em" ? "" : tone,
  };
}
function filteredTransfers() {
  const tr = (S.extra.transfers && S.extra.transfers.transfers) || [];
  const f = S.filters;
  const q = (f.txq || "").trim().toLowerCase();
  const now = Date.now() / 1000;
  return tr
    .filter((t) => {
      const stakeOut = t.type === "out" && /stake/i.test(String(t.label || ""));
      if (f.tx === "in" && t.type !== "in") return false;
      if (f.tx === "out" && t.type !== "out") return false;
      if (f.tx === "rewards" && !(t.type === "in" && (t.kind === "staking" || t.kind === "miner" || t.kind === "mining"))) return false;
      if (f.tx === "staking" && !(stakeOut || (t.type === "in" && t.kind === "staking"))) return false;
      if (f.txRange !== "all") {
        const tt = estTime(t.height);
        const hours = f.txRange === "24h" ? 24 : 168;
        if (tt == null || now - tt > hours * 3600) return false;
      }
      if (q) {
        const hay = [t.type, t.kind, t.label, t.address, t.id, t.commitment, t.height].filter((x) => x != null).join(" ").toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    })
    .sort((a, b) => (num(b.height) || 0) - (num(a.height) || 0));
}
function txRowHtml(t) {
  const i = ((S.extra.transfers && S.extra.transfers.transfers) || []).indexOf(t);
  const m = txMeta(t);
  return `<button class="tx-row" onclick="openTxDetail(${i})" aria-label="${esc(m.title + " " + m.amountText)}">
    <div class="tx-main"><div class="lr-ic ${m.iconTone}">${icon(m.ic)}</div><div style="min-width:0"><div class="tx-t">${esc(m.title)}</div><div class="tx-s">${esc(m.sub)}${t.height != null ? " · block " + fmtN(t.height) : ""}</div></div></div>
    <div class="tx-amt ${m.cls}">${m.sign}${esc(m.amountText)}</div>
    <div class="tx-c tnum">${fmtN(t.confirmations)}</div>
    <div class="tx-st"><span class="chip ${m.toneS}">${icon("check")}${esc(m.statusLabel)}</span></div>
    <div class="tx-d">${t.height != null ? fmtEstTime(t.height) : "pending"}</div>
  </button>`;
}
function krow(k, v, cls) {
  return `<div class="krow"><span class="kk">${k}</span><span class="kv ${cls || ""}">${v}</span></div>`;
}
function chip(text, tone, ic) {
  return `<span class="chip ${tone || "neutral"}">${ic ? icon(ic) : ""}${esc(text)}</span>`;
}
function statCard(o) {
  return `<div class="stat ${o.tone || ""}"><div class="st-ic">${icon(o.icon || "info")}</div><div class="st-body"><div class="st-k">${esc(o.k)}</div><div class="st-v ${o.vcls || ""}">${o.v}</div><div class="st-s">${o.s || ""}</div>${o.chip ? `<div class="st-chip">${o.chip}</div>` : ""}</div></div>`;
}
function chartCard(id, title, ic, sub, hasData, emptyHtml, legend, cls) {
  return `<div class="card chart-card ${cls || ""}"><div class="card-h">${ic ? `<div class="card-ic ${cls || ""}">${icon(ic)}</div>` : ""}<h2>${esc(title)}</h2>${sub ? `<span class="card-sub">${sub}</span>` : ""}</div><div class="chart-body">${hasData ? `<canvas class="chart-canvas" data-chart="${id}" id="${id}"></canvas>` : `<div class="chart-empty">${emptyHtml}</div>`}</div>${legend ? `<div class="chart-legend">${legend}</div>` : ""}</div>`;
}

/* ------------------------------------------------------------------------------------------------
   10. Chrome: navigation, topbar, sidebar
   ------------------------------------------------------------------------------------------------ */
const NAV = [
  { id: "overview", label: "Overview", short: "Overview", icon: "home" },
  { id: "wallet", label: "Wallet", short: "Wallet", icon: "wallet" },
  { id: "staking", label: "Staking & Voting", short: "Stake", icon: "layers" },
  { id: "rewards", label: "Rewards", short: "Rewards", icon: "gift" },
  { id: "mining", label: "Mining", short: "Mining", icon: "hammer" },
  { id: "node", label: "Node & Storage", short: "Node", icon: "server" },
  { id: "system", label: "System", short: "System", icon: "activity" },
  { id: "settings", label: "Settings", short: "Settings", icon: "settings" },
];
function renderNav() {
  const sn = $("sideNav");
  if (sn) {
    // The native Node screen (status, battery, storage, service controls) sits in the sidebar
    // right below "System"; it exists only inside the Android app (Z0Native.openNodeScreen).
    const nativeNode = nativeHas("openNodeScreen")
      ? `<button class="side-link" onclick="openNodeScreen()" title="Node screen — native status, battery, storage and service controls">${icon("cpu")}<span class="lbl">Node screen</span></button>`
      : "";
    sn.innerHTML = NAV.map((n) => `<button class="side-link ${S.tab === n.id ? "active" : ""}" onclick="openTab('${n.id}')" title="${esc(n.label)}" aria-current="${S.tab === n.id ? "page" : "false"}">${icon(n.icon)}<span class="lbl">${esc(n.label)}</span></button>` + (n.id === "system" ? nativeNode : "")).join("");
  }
  const bn = $("bottomNav");
  if (bn) {
    bn.innerHTML = NAV.map((n) => `<button class="bn-item ${S.tab === n.id ? "on" : ""}" onclick="openTab('${n.id}')" aria-label="${esc(n.label)}" aria-current="${S.tab === n.id ? "page" : "false"}">${icon(n.icon)}<span class="bn-l">${esc(n.short)}</span></button>`).join("");
  }
}
function openNodeScreen() {
  if (nativeHas("openNodeScreen")) {
    try {
      Z0Native.openNodeScreen();
      return;
    } catch (e) {}
  }
  toast("The native Node screen is available in the Gabara Z0 Node app", "info", 2400);
}
function renderTopbar() {
  const el = $("topbar");
  if (!el) return;
  const s = S.status || {};
  const n = s.node || {};
  const y = s.system || {};
  const ws = walletState();
  let nodeCls = "warn";
  let nodeTxt = "Node starting…";
  if (!n.running) {
    nodeCls = "bad";
    nodeTxt = "Node offline";
  } else if (n.rpc_ok) {
    nodeCls = "ok";
    nodeTxt = "Node online";
  }
  let walCls = "neutral";
  let walTxt = "Voting-only";
  let walIc = "shield-plain";
  if (!S.connected) {
    walCls = "warn";
    walTxt = "Wallet status unknown";
    walIc = "eye";
  } else if (ws.mode !== "voting-only") {
    if (ws.unlocked) {
      walCls = "ok";
      walTxt = "Wallet unlocked";
      walIc = "unlock";
    } else if (ws.daemonPaused) {
      walCls = "warn";
      walTxt = "Staking paused — wallet operation in progress";
      walIc = "layers";
    } else if (ws.staking) {
      walCls = "blue";
      walTxt = "Staking active";
      walIc = "layers";
    } else if (ws.watchOnly) {
      walCls = "neutral";
      walTxt = "Watch-only · locked";
      walIc = "eye";
    } else {
      walCls = "neutral";
      walTxt = "Wallet locked";
      walIc = "lock";
    }
  }
  const bat = num(y.battery_level);
  const charging = y.battery_status === "charging" || y.usb_powered || y.ac_powered;
  el.innerHTML = `
    <div class="tb-item tb-only-sm" title="Gabara z0 Node"><span class="brand-mark tb-mark">Z0</span><b class="tb-name">Gabara z0 Node</b></div>
    <div class="tb-item tb-hide-sm" title="Node status"><span class="pill-dot ${nodeCls}"></span><span>${esc(nodeTxt)}</span></div>
    <div class="tb-sep tb-hide-sm"></div>
    <div class="tb-item tb-hide-sm" title="Chain height">${icon("layers")}<span class="tnum">Height ${fmtN(n.height)}</span></div>
    <div class="tb-sep tb-hide-sm"></div>
    <div class="tb-item tb-hide-sm" title="Peers">${icon("wifi")}<span class="tnum">${n.peers && n.peers.count != null ? n.peers.count : "—"} peer${n.peers && n.peers.count === 1 ? "" : "s"}</span></div>
    <div class="sp"></div>
    <div class="tb-item tb-hide-sm" title="Battery">${icon(charging ? "zap" : "battery")}<span class="tnum">${bat != null ? bat + "%" : "—"}</span></div>
    <div class="tb-item tb-hide-sm" id="tbClock">${fmtTime(s.now || Date.now() / 1000)}</div>
    <button class="icon-btn" onclick="toggleTheme()" id="themeBtn" title="Switch to ${GabaraLooks.base(S.prefs.theme) === "light" ? "dark" : "light"} theme" aria-label="Toggle theme"><span id="themeIc">${icon(GabaraLooks.base(S.prefs.theme) === "light" ? "moon" : "sun")}</span></button>
    <button class="status-chip tb-wallet ${walCls}" onclick="openTab('wallet')" title="Open the wallet">${icon(walIc)}<span>${esc(walTxt)}</span>${icon("chev-down")}</button>`;
}
function renderSideFoot() {
  const el = $("sideFoot");
  if (!el) return;
  const s = S.status || {};
  const n = s.node || {};
  const ws = walletState();
  const online = n.running && n.rpc_ok;
  const ver = s.app_version || "…";
  el.innerHTML = `
    <div class="sf-row"><span class="sf-title">Node</span><span class="${online ? "ok" : "bad"}"><span class="pill-dot ${online ? "ok" : "bad"}"></span> ${online ? "Online" : n.running ? "Starting" : "Offline"}</span></div>
    <div class="sf-row"><span>Height</span><b class="tnum">${fmtN(n.height)}</b></div>
    <div class="sf-row"><span>Peers</span><b class="tnum">${n.peers && n.peers.count != null ? n.peers.count : "—"}</b></div>
    <div class="sf-row"><span>Storage free</span><b class="tnum">${fmtKb((s.system || {}).storage_avail_kb)}</b></div>
    <div class="sf-ver">${esc(ver)}${(s.core_version || s.upstream_z0_version) ? " · core " + esc(s.core_version || s.upstream_z0_version) : ""}</div>`;
  const app = $("app");
  if (app) app.classList.toggle("collapsed", !!S.prefs.collapsed);
  const ti = $("sideToggleIc");
  if (ti) ti.innerHTML = icon(S.prefs.collapsed ? "chev-right" : "chev-left");
}
function parseHash() {
  const h = String(location.hash || "").replace(/^#\/?/, "");
  if (!h) return null;
  const p = h.split("/");
  return { tab: p[0], sub: p[1] || null };
}
const TAB_DEFAULT_SUB = { staking: "overview", node: "node", system: "resources", settings: "wallet" };
const NAV_STACK_MAX = 40;
function navPush() {
  // WP3 F001: remember where we were so Android Back can return to the previous tab/sub-page.
  if (!S.navStack) S.navStack = [];
  const cur = { tab: S.tab, sub: (S.sub && S.sub[S.tab]) || null };
  const top = S.navStack[S.navStack.length - 1];
  if (!top || top.tab !== cur.tab || (top.sub || null) !== (cur.sub || null)) {
    S.navStack.push(cur);
    if (S.navStack.length > NAV_STACK_MAX) S.navStack.shift();
  }
}
function navGo(tab, sub, opts) {
  S.tab = tab;
  if (sub) S.sub[tab] = sub;
  closeMenus();
  try {
    const h = "#/" + tab + (S.sub[tab] ? "/" + S.sub[tab] : "");
    if (location.hash !== h) history.replaceState(null, "", h);
  } catch (e) {}
  renderNav();
  renderView(true);
  if (!opts || !opts.keepScroll) window.scrollTo({ top: 0, behavior: "auto" });
  loadTabData(tab);
}
function openTab(tab, sub, opts) {
  if (!NAV.some((n) => n.id === tab)) tab = "overview";
  // WP3 F001: every forward navigation (not a Back restore) is pushed on the Back stack.
  if ((!opts || opts.fromBack !== true) && S.status && (S.tab !== tab || (sub && sub !== S.sub[S.tab]))) navPush();
  navGo(tab, sub, opts);
}
function openSub(sub) {
  if (S.status && S.sub[S.tab] !== sub) navPush();
  S.sub[S.tab] = sub;
  try {
    history.replaceState(null, "", "#/" + S.tab + "/" + sub);
  } catch (e) {}
  renderView(true);
  loadTabData(S.tab);
}
/* WP3 F001: Android Back bridge. DashboardActivity.onBackPressed calls window.z0Back() through
   evaluateJavascript; true means the page consumed the press: an open menu closes, an open
   dialog closes (same as Cancel), the setup wizard steps back (never dismissed by Back at step
   1), the wizard sub-page order is restored, then the previous tab / sub-page, else a sub-page
   falls back to its tab's default and any other tab to Overview. At the top level (Overview)
   it returns false so Android falls back to WebView history and then leaves the app. */
window.z0Back = function () {
  try {
    if (Array.from(document.querySelectorAll(".menu")).some((m) => !m.classList.contains("hidden"))) {
      closeMenus();
      return true;
    }
    const ov = $("overlay");
    if (ov && (overlayKind === "wizard" || (S.wizard.open && ov.querySelector(".wiz-modal")))) {
      if (S.wizard.step > 0) wizBack();
      return true; // never leave the app while the wizard is open
    }
    if (overlayKind === "dialog" || (ov && ov.innerHTML.trim() !== "")) {
      closeOverlay();
      return true;
    }
    if (S.navStack && S.navStack.length) {
      const prev = S.navStack.pop();
      const tab = NAV.some((n) => n.id === prev.tab) ? prev.tab : "overview";
      const sub = tab !== "overview" ? prev.sub || TAB_DEFAULT_SUB[tab] || null : null;
      navGo(tab, sub, { fromBack: true });
      return true;
    }
    if (S.tab && S.tab !== "overview") {
      const dflt = TAB_DEFAULT_SUB[S.tab];
      if (dflt && S.sub[S.tab] && S.sub[S.tab] !== dflt) {
        navGo(S.tab, dflt, { fromBack: true });
        return true;
      }
      navGo("overview", null, { fromBack: true });
      return true;
    }
    return false;
  } catch (e) {
    return false;
  }
};
/* <details> blocks: keep them open (or closed) across view re-renders. Use detAttr(key) in the
   opening tag; the ontoggle handler records the user's choice in S.openDet[key]. */
function detAttr(key) {
  return `data-det="${esc(key)}"${S.openDet[key] ? " open" : ""} ontoggle="detToggle('${key}',this.open)"`;
}
function detToggle(key, open) {
  S.openDet[key] = !!open;
}
function renderView(force) {
  if (!S.status) return;
  const v = $("view");
  if (!v) return;
  const ae = document.activeElement;
  if (!force && ae && /^(INPUT|TEXTAREA|SELECT)$/.test(ae.tagName) && v.contains(ae)) return;
  let html = "";
  const tab = S.tab;
  if (tab === "overview") html = viewOverview();
  else if (tab === "wallet") html = viewWallet();
  else if (tab === "staking") html = viewStaking();
  else if (tab === "rewards") html = viewRewards();
  else if (tab === "mining") html = viewMining();
  else if (tab === "node") html = viewNode();
  else if (tab === "system") html = viewSystem();
  else if (tab === "settings") html = viewSettings();
  // Keep the mounted wallet-eye host DOM node across re-renders so a genuine lock/unlock
  // transition animates instead of being re-created (initial mounts snap to the current state).
  const oldEye = v.querySelector("[data-wallet-eye-host]");
  if (oldEye && oldEye === walletEyeHostEl) oldEye.remove();
  v.innerHTML = html;
  const newEye = v.querySelector("[data-wallet-eye-host]");
  if (oldEye && oldEye === walletEyeHostEl && newEye) newEye.replaceWith(oldEye);
  GabaraLooks.decorate(v, S.prefs.theme);
  paintCharts();
  syncWalletEye();
  if (tab === "system" && (S.sub.system || "resources") === "diagnostics" && S.logs.data) renderLogViewer();
  if (tab === "staking" && (S.sub.staking || "overview") === "overview" && S.openDet["adv-details"]) loadDaemonLog();
  // rc11: background status polling no longer re-creates the setup wizard overlay here. The
  // wizard is rendered only by explicit actions (step changes, native permission callbacks, a
  // dialog closing) so it never flickers or restarts its entrance animation on each poll.
}

let walletEyeApi = null;
let walletEyeHostEl = null;
let walletEyeLastState = null;
let walletEyeSuspended = false;
// v3.2.0 theme pack: true only while the large kit eye (.gz-real-eye) is mounted in the eclipse
// theme. Set after a successful kit mount and false on the classic eye/fallback path.
let renderedEclipseEye = false;
function syncWalletEye(opts) {
  opts = opts || {};
  const host = document.querySelector("[data-wallet-eye-host]");
  const eclipse = S.prefs.theme === "eclipse";
  if (walletEyeApi && (walletEyeHostEl !== host || renderedEclipseEye !== eclipse)) {
    try {
      walletEyeApi.destroy();
    } catch (e) {}
    walletEyeApi = null;
    walletEyeHostEl = null;
    walletEyeLastState = null;
    renderedEclipseEye = false;
  }
  const lbl = document.querySelector("[data-wallet-eye-label]");
  if (walletEyeSuspended || document.hidden) {
    if (host && host.dataset) host.dataset.eyeState = "unknown";
    if (lbl) lbl.textContent = walletEyeLabel("unknown");
    if (!document.hidden && walletEyeApi && walletEyeLastState !== "unknown") {
      try {
        walletEyeApi.setState("unknown", false);
      } catch (e) {}
      walletEyeLastState = "unknown";
    }
    return;
  }
  if (!host || !window.GabaraWalletEye || typeof window.GabaraWalletEye.mount !== "function") {
    if (lbl) lbl.textContent = walletEyeLabel("unknown");
    return;
  }
  if (!walletEyeApi) {
    try {
      if (eclipse) {
        try {
          walletEyeApi = GabaraLooks.mountEye(host);
          renderedEclipseEye = true;
        } catch (e) {
          renderedEclipseEye = false;
          walletEyeApi = window.GabaraWalletEye.mount(host);
        }
      } else {
        renderedEclipseEye = false;
        walletEyeApi = window.GabaraWalletEye.mount(host);
      }
      walletEyeHostEl = host;
      walletEyeLastState = null;
    } catch (e) {
      walletEyeApi = null;
      renderedEclipseEye = false;
      return;
    }
  }
  const st = walletEyeState();
  if (host.dataset) host.dataset.eyeState = st;
  if (lbl) lbl.textContent = walletEyeLabel(st);
  if (walletEyeLastState === st && !opts.force) return;
  const reduced = !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const appAnim = !perfReduceAnim();
  if (walletEyeLastState === null || opts.force) {
    // Initial render / remount / return from background: authoritative confirmed state, no animation.
    try {
      walletEyeApi.setState(st, false);
    } catch (e) {}
  } else {
    // Only genuine transitions animate, and only for the locked/unlocked pair; the component
    // snaps closed for unknown/attest-only and honours reduced motion itself.
    const tween = appAnim && !reduced && (st === "unlocked" || st === "locked");
    try {
      walletEyeApi.setState(st, tween);
    } catch (e) {}
  }
  walletEyeLastState = st;
}
function walletEyeDebug() {
  return {
    state: walletEyeState(),
    shown: walletEyeLastState,
    mounted: !!walletEyeApi,
    hostConnected: !!(walletEyeHostEl && walletEyeHostEl.isConnected),
    suspended: walletEyeSuspended,
    reduceAnim: perfReduceAnim(),
  };
}
function renderChrome() {
  renderNav();
  renderTopbar();
  renderSideFoot();
}
function tickClock() {
  const el = $("tbClock");
  if (el) el.textContent = fmtTime(Date.now() / 1000);
}

/* ---- Wallet spending-status eye (decorative Eclipse eye drawn locally on Canvas; the earlier
   SVG indicator is the component's fallback when Canvas is unavailable) ----
   Only the confirmed spending-unlock state is passed to the eye. It stays closed for
   locked / attest-only / unknown / disconnected and opens only after /api/status confirms
   wallet.unlocked === true for a full local wallet. No keys, balances, passphrases, tokens or
   API calls live in the component. */
function walletEyeStateFor(connected, status) {
  if (!connected || !status) return "unknown";
  const wl = status.wallet || {};
  if ((wl.mode || "voting-only") !== "full" || !wl.wallet_exists) return "locked";
  const w = S.watch && typeof S.watch === "object" ? S.watch : null;
  // v3.2.0: the eye opens ONLY when the read-only watch snapshot itself confirms an open eye with
  // spending unlocked, screen unlocked and a fresh live canonical full-view scan. A locked
  // spending session (spending_locked / screen_locked) or a stale/unavailable snapshot keeps the
  // eye closed, whatever the unlocked flag says. Watch off keeps the original confirmed-state rule.
  if (w && w.watch === true) {
    const spLocked = w.spending_locked !== false;
    const scrLocked = w.screen_locked === true;
    const live = String(w.balance_state || "").toLowerCase() === "live" && String(w.indicator || "").toLowerCase() === "green";
    if (w.eye_open === true && !spLocked && !scrLocked && live && wl.unlocked === true) return "unlocked";
    if (wl.staking_locked === true || wl.daemon_running === true) return "attest-only";
    return "locked";
  }
  // Even with monitoring disabled, a reported spending/screen lock always keeps the eye closed.
  if (w && (w.spending_locked === true || w.screen_locked === true)) {
    if (wl.staking_locked === true || wl.daemon_running === true) return "attest-only";
    return "locked";
  }
  if (wl.unlocked === true) return "unlocked";
  if (wl.staking_locked === true || wl.daemon_running === true) return "attest-only";
  return "locked";
}
function walletEyeState() {
  return walletEyeStateFor(S.connected, S.status);
}
function walletEyeLabel(st) {
  switch (st) {
    case "unlocked":
      return "Wallet unlocked — spending session open, eye open";
    case "attest-only":
      return "Automatic attestations running — spending locked, eye closed";
    case "locked":
      return "Wallet locked — spending locked, eye closed";
    default:
      return "Wallet status unknown — eye closed";
  }
}
function heroRingHtml() {
  const st = walletEyeState();
  return `<div class="hero-ring"><div class="inner" data-wallet-eye-host aria-hidden="true"></div></div><span class="sr-only" data-wallet-eye-label role="status" aria-live="polite">${esc(walletEyeLabel(st))}</span>`;
}

/* ------------------------------------------------------------------------------------------------
   11. OVERVIEW
   ------------------------------------------------------------------------------------------------ */
// WP2 C1 (F107): replay progress. The Android service reads "z0d: loading blocks N%" from the
// z0d log and reports core_replay_active / core_replay_percent / core_replay_kind in /api/status.
// The replay reopens the stored chain from the last checkpoint (or the whole store when no
// checkpoint is usable); proofs already verified are not checked again. The version comes from
// core_running_version || core_version (never a hard-coded version), and "First replay after the
// core update" is shown only when NodeService reports replay_kind == "first_after_update"
// (run/replay-pending.json written by the update that replaced the core, consumed when the
// replay completes).
function replayBannerHtml(s) {
  s = s || S.status || {};
  if (s.core_replay_active !== true) return "";
  const p = numOrNull(s.core_replay_percent);
  const pct = p != null && p >= 0 && p < 100 ? " — " + Math.round(p) + "%" : "";
  const ver = String(s.core_running_version || s.core_version || "").trim();
  const core = ver ? "The z0 " + esc(ver) + " core" : "The node core";
  const first = s.core_replay_kind === "first_after_update";
  const lead = first ? "First replay after the core update" : "Replaying saved blocks";
  return ` <div class="banner info mb12" data-core-replay${first ? ' data-replay-kind="first_after_update"' : ""}>${icon("refresh")}<div class="bn-body"><b>${lead}${pct}…</b> ${core} is reopening the stored chain from the last checkpoint (or the whole store when no checkpoint is usable). Proofs already verified are not checked again. Restarts are paused while the replay makes progress; the percentage is read from the z0d log.</div></div>`;
}
/* WP2 C2 (F032): while the Android service reports a pending/blocked v3 migration (status
   migration_pending / migration_blocked / migration_reason / migration_note), show what is
   happening instead of an offline node. Pending = amber, blocked = red. */
function migrationBannerHtml(s) {
  s = s || S.status || {};
  if (s.migration_pending === true) {
    const blocked = s.migration_blocked === true;
    const why = String(s.migration_reason || s.migration_note || "").trim();
    if (blocked) {
      return `<div class="banner bad mb12" data-migration data-migration-blocked="true">${icon("alert")}<div class="bn-body"><b>Update blocked.</b> The update did not run and nothing was changed${why ? ": " + esc(why) : ""}. The node stays stopped until this is resolved (see docs/MIGRATION_V3.md).</div></div>`;
    }
    return `<div class="banner warn mb12" data-migration>${icon("refresh")}<div class="bn-body"><b>Updating app files…</b> ${why ? esc(why) + ". " : ""}The node starts automatically when this finishes.</div></div>`;
  }
  // WP2 C3 (F146): the persisted v3 migration marker (run/migration-v3.json) that is not
  // complete and carries a note (a deferred/blocked step recorded by the Android service, e.g.
  // a leftover wallet process that did not stop) is shown with the recovery action.
  const m = s.migration && typeof s.migration === "object" ? s.migration : null;
  if (m && m.complete === false && m.note) {
    // WP2 C3 review (F146): the note written by the Android service already carries its recovery
    // wording (native button + web dashboard path); only add the dashboard hint when it does not.
    const note = String(m.note);
    const tail = /Recovery:/i.test(note) ? "" : " — Recovery: tap Stop all services in the app (web dashboard: System → Services → Stop all services), then reopen the app.";
    return `<div class="banner warn mb12" data-migration-note>${icon("refresh")}<div class="bn-body"><b>Update migration:</b> ${esc(note)}${tail}</div></div>`;
  }
  return "";
}
function viewOverview() {
  const s = S.status || {};
  const n = s.node || {};
  const f = s.finality || {};
  const v = s.voter || {};
  const y = s.system || {};
  const st = s.storage || {};
  const ws = walletState();
  const stake = S.node.stake;
  const fin = S.node.finality || f;
  const h = holdings();
  const rd = rewardsData();
  const snap = balanceSnapshot();
  const syncSt = nodeSyncState(s);
  const sync = syncLabel(syncSt, numOrNull(s.core_replay_percent));
  let html = migrationBannerHtml(s) + replayBannerHtml(s);
  // storage warnings (rc11: measured physical growth only; "Calculating after synchronisation" during sync)
  const est = y.storage_est || {};
  const syncPhaseOv = storageSyncPhase(st, y);
  const storeStat = storageStats(st, y);
  const dl = storeStat.daysLeft;
  if (est.low_storage_stop) {
    html += `<div class="banner bad mb12">${icon("alert")}<div class="bn-body"><b>Low storage stop active.</b> The node paused to protect your data. Free space (currently ${fmtKb(y.storage_avail_kb)}) and restart it from <button class="link-btn" onclick="openTab('node')">Node &amp; Storage</button>.</div></div>`;
  } else if (est.warn_tier || (dl != null && dl < 3)) {
    html += `<div class="banner warn mb12">${icon("alert")}<div class="bn-body"><b>Storage is running low:</b> ${fmtKb(y.storage_avail_kb)} free${dl != null ? ", " + daysLeftText(dl, false) + " at the current measured growth rate" : ""}. See <button class="link-btn" onclick="openTab('node','storage')">Node &amp; Storage</button> for growth history and safe-stop timing.</div></div>`;
  }
  // HERO
  const mode = ws.mode;
  let hero = "";
  if (mode === "voting-only") {
    hero = `<div class="hero"><div class="hero-inner"><div class="hero-left">${heroRingHtml()}<div><div class="hero-label">${icon("check-circle")} Local chain height</div><div class="hero-total">${fmtN(n.height)}</div><div class="hero-verified">${esc(n.network || "z0-main")} · ${esc(sync)} · voting-only mode (no wallet on this device)</div><div class="hero-eye-text" id="eyeStateText" role="status">${esc(eyeStateTextNow())}</div></div></div>
      <div class="hero-break">
        ${hb("","server","Node", n.running && n.rpc_ok ? "Online" : n.running ? "Starting" : "Stopped", (n.peers && n.peers.count != null ? n.peers.count + " peer(s)" : ""), n.running && n.rpc_ok ? "em" : "amber")}
        ${hb("","layers","Epoch", n.epoch != null ? String(n.epoch) : "—", n.epoch != null ? "next " + (n.epoch + 1) : "", "blue")}
        ${hb("","users","Voter", v.running ? "Running" : "Stopped", v.running ? "journal " + (v.initialized ? "present" : "missing") : "", v.running ? "violet" : "amber")}
        ${hb("","shield","Network finality", f.mode === "none" || !f.mode ? "Inactive" : String(f.mode), f.stake_floor_met === false ? "stake floor not met" : f.active ? "active" : "", f.mode && f.mode !== "none" ? "em" : "amber")}
        ${hb("","drive","Storage free", fmtKb(y.storage_avail_kb), dl != null ? daysLeftText(dl, true) + " to safe stop" : syncPhaseOv === "syncing" ? "Calculating after synchronisation" : "", dl != null && dl < 3 ? "red" : dl != null && dl < 5 ? "amber" : "neutral")}
        ${hb("","gift","Staking rewards", "—", "enable the wallet to stake", "neutral")}
      </div></div>
      <div class="qa-grid">
        <button class="btn btn-primary btn-lg" onclick="openTab('wallet')">${icon("wallet")}Enable wallet</button>
        <button class="btn btn-blue btn-lg" onclick="openTab('staking')">${icon("layers")}Staking &amp; voting</button>
        <button class="btn btn-ghost btn-lg" onclick="openTab('node')">${icon("server")}Node &amp; storage</button>
        <button class="btn btn-ghost btn-lg" onclick="openTab('settings')">${icon("settings")}Settings</button>
      </div></div>`;
  } else if (!ws.exists) {
    hero = `<div class="hero"><div class="hero-inner"><div class="hero-left">${heroRingHtml()}<div><div class="hero-label">${icon("wallet")} No wallet on this device yet</div><div class="hero-total">${ws.watchOnly ? "Watch-only" : "Set up wallet"}</div><div class="hero-verified">${ws.watchOnly ? "Import a view key to watch balances without spending keys." : "Create a new wallet or import your existing one to see holdings and stake."}</div><div class="hero-eye-text" id="eyeStateText" role="status">${esc(eyeStateTextNow())}</div></div></div>
      <div class="hero-break">${hb("","server","Node", n.running && n.rpc_ok ? "Online" : "—", "height " + fmtN(n.height), "em")}${hb("","layers","Epoch", n.epoch != null ? String(n.epoch) : "—", "", "blue")}${hb("","users","Voter", v.running ? "Running" : "Stopped", "", v.running ? "violet" : "amber")}</div></div>
      <div class="qa-grid"><button class="btn btn-primary btn-lg" onclick="openTab('wallet')">${icon("wallet")}${ws.watchOnly ? "Import view key" : "Create or import wallet"}</button><button class="btn btn-ghost btn-lg" onclick="openTab('node')">${icon("server")}Node &amp; storage</button><button class="btn btn-ghost btn-lg" onclick="openTab('system')">${icon("activity")}System</button><button class="btn btn-ghost btn-lg" onclick="openTab('settings')">${icon("settings")}Settings</button></div></div>`;
  } else {
    const locked = !ws.unlocked;
    const stale = snap.watch ? false : !S.extra.balance && !!(ws.wl.balance);
    const sy = walletSyncInfo(ws);
    const totalTxt = snap.watch ? (snap.live ? fmtAtomsZ0(snap.total) : "—") : h.total != null ? fmtZ0(h.total, 4) : locked ? "Locked" : "…";
    const verified = !S.connected
      ? "Connection lost — wallet state unknown"
      : snap.watch
        ? snap.live
          ? "Live balance — read-only full view key · scan height " + fmtN(snap.scanHeight) + " / node height " + fmtN(snap.nodeHeight) + (snap.spendingLocked ? " · spending locked" : "")
          : snap.state === "stale"
            ? "Balance stale — " + (snap.staleReason || snap.statusText || "catching up")
            : snap.state === "cached"
              ? "Cached snapshot — live balances while locked are off"
              : "Balance unavailable — " + (snap.staleReason || snap.statusText || "not available")
        : locked
          ? ws.stakingLocked
            ? "Automatic attestations running · spending locked · snapshot at height " + fmtN(h.b && h.b.height)
            : "Wallet locked · " + (h.b ? "cached snapshot at height " + fmtN(h.b.height) : "unlock to load balances")
          : "Verified on chain" + (h.b && h.b.height != null ? " (height " + fmtN(h.b.height) + ")" : "");
    const ovSnapChip = snap.watch ? (snap.live ? ` <span class="chip ok" style="margin-left:4px">Live</span>` : snap.state === "unavailable" ? ` <span class="chip bad" style="margin-left:4px">Unavailable</span>` : snap.state === "cached" ? ` <span class="chip neutral" style="margin-left:4px">cached</span>` : "") : "";
    hero = `<div class="hero"><div class="hero-inner">
      <div class="hero-left">${heroRingHtml()}<div>
        <div class="hero-label">${icon("check-circle")} Verified Holdings${ovSnapChip}${balanceStaleChip(ws)}</div>
        <div class="hero-total">${esc(totalTxt)}</div>
        <div class="hero-verified">${esc(verified)}${stale ? " · " + icon("refresh", "sm") + " cached" : ""}</div>
        <div class="hero-eye-text" id="eyeStateText" role="status">${esc(eyeStateTextNow())}</div>
      </div></div>
      <div class="hero-break">
        ${hb("wallet","wallet","Available Balance", snap.watch ? (snap.live ? fmtAtomsZ0(snap.spendable) : "—") : h.spendable != null ? fmtZ0(h.spendable, 4) : "—", snap.watch ? (snap.live ? "spendable now" : "—") : "spendable now", "em")}
        ${hb("layers","layers","Bonded Balance", snap.watch ? (snap.live ? fmtAtomsZ0(snap.bonded) : "—") : h.bonded != null ? fmtZ0(h.bonded, 4) : "—", snap.watch ? (snap.live ? (snap.bondCount != null ? snap.bondCount + " bonds" : "bond count unavailable") : "—") : h.bondsKnown ? h.bonds.count + " bonds · " + h.bonds.list.filter((b) => b.status === "active").length + " active" : "unlock to refresh bonds", "blue")}
        ${hb("gift","gift","Immature Balance", snap.watch ? (snap.live ? fmtAtomsZ0(snap.immature) : "—") : h.immature != null ? fmtZ0(h.immature, 4) : "—", snap.watch ? (snap.live ? "rewards maturing" : "—") : "rewards maturing", "violet")}
        ${hb("zap","zap","Active Stake", h.active != null ? fmtZ0(h.active, 4) : "—", h.bondsKnown ? h.bonds.list.filter((b) => b.status === "active").length + " bond(s) earning" : "—", "amber")}
        ${hb("layers","layers","Pending Stake", h.pending != null ? fmtZ0(h.pending, 4) : "—", h.bondsKnown ? h.bonds.list.filter((b) => b.status === "pending").length + " bond(s) activating" : "—", "blue")}
        ${hb("gift","gift","Recorded Rewards", h.recorded != null ? fmtZ0(h.recorded, 6) : "—", h.recorded != null ? "not added again" : "—", "em")}
      </div>
    </div>
    <div class="qa-grid">
      <button class="btn btn-primary btn-lg" onclick="openReceive()" ${!ws.unlocked ? 'title="Unlock the wallet to receive with QR"' : ""}>${icon("receive")}Receive Z0</button>
      <button class="btn btn-blue btn-lg" onclick="openSend()" ${ws.watchOnly ? 'disabled title="Watch-only wallets cannot send"' : (!ws.unlocked ? 'title="Unlock the wallet to send"' : "")}>${icon("send")}Send Z0</button>
      <button class="btn btn-ghost btn-lg" onclick="${ws.watchOnly ? "openTab('staking','bonds')" : "openStakeModal()"}" ${ws.watchOnly ? 'disabled title="Watch-only wallets cannot stake"' : (!ws.unlocked ? 'title="Unlock the wallet to stake"' : "")}>${icon("layers")}Stake Z0</button>
      <button class="btn btn-ghost btn-lg" onclick="openTab('staking','voting')">${icon("users")}Manage Voting</button>
    </div>
    ${ws.stakingLocked ? `<div class="banner ok mt12">${icon("lock")}<div class="bn-body"><b>Automatic attestations are running.</b> The wallet is locked for spending; the staking daemon holds only the restricted staking key (attest, not spend). <button class="link-btn" onclick="openTab('wallet')">Unlock to send or manage funds</button>.</div></div>` : ""}
    </div>`;
  }
  html += hero;
  html += walletSyncBanner(ws);
  html += overviewSnapshotHtml();

  // STATUS CARDS
  const peers = n.peers && n.peers.count != null ? n.peers.count : null;
  const epochCls = ws.bonds ? ws.bonds.count : null;
  const daemonTxt = daemonStatusLabel(ws);
  const offences = Array.isArray(f.offences) ? f.offences.length : 0;
  const finalityActive = f.mode && f.mode !== "none";
  const voteTxt = !v.running ? "Not running" : finalityActive ? "Voting active" : "Ready";
  const voteSub = v.running ? "Voter running · " + offences + " offence" + (offences === 1 ? "" : "s") : "Voter process is not running";
  // v3.2.0: the Storage tile is phase-aware and never shows the old linear lifespan; the tone
  // comes from the low-storage hold or the reserve-first warning only.
  const ovFc = fcOf(st);
  const ovSaver = saverInfo(st, s);
  const ovTimeDays = ovFc && ovFc.time_to_reserve && ovFc.time_to_reserve.state === "estimate" ? numOrNull(ovFc.time_to_reserve.days) : null;
  const ovReserveDays = ovFc ? numOrNull(ovFc.reserve_first_time_days) : null;
  const storeTxt = est.low_storage_stop
    ? "Low-storage stop"
    : !ovFc
      ? (dl != null ? (dl < 3 ? "Critical" : dl < 5 ? "Monitor" : "Healthy") : y.storage_avail_kb != null ? "Free " + fmtKb(y.storage_avail_kb) : "—")
      : ovFc.phase === "paused_blocked"
        ? "Paused or blocked"
        : ovFc.phase === "insufficient_data"
          ? "Insufficient data"
          : ovFc.reserve_first === true && (ovFc.phase === "filling" || ovFc.phase === "eligible")
            ? "Reserve before fill"
            : "Healthy";
  let ovLead;
  if (ovFc) {
    if (ovFc.phase === "filling") {
      ovLead = ovFc.reserve_first === true
        ? "Reserve reached before fill" + (ovReserveDays != null ? " — ~" + fcDays2(ovReserveDays) + " days" : "")
        : (numOrNull(ovFc.eligibility_eta_days) != null ? "Filling — ~" + fcDays2(ovFc.eligibility_eta_days) + " days to full window" : "Filling retention window");
    } else if (ovFc.phase === "eligible") {
      ovLead = "Eligible for pruning";
    } else if (ovFc.phase === "reclaiming") {
      ovLead = "Reclaiming space";
    } else if (ovFc.phase === "steady_growth") {
      ovLead = ovTimeDays != null ? "~" + fcDays2(ovTimeDays) + " days to stop reserve (measured)" : "Steady growth measured";
    } else if (ovFc.phase === "off") {
      ovLead = "Archive mode — nothing pruned";
    } else {
      ovLead = String(ovFc.phase_label || ovFc.phase);
    }
  } else {
    ovLead = syncPhaseOv === "syncing" ? "Calculating after synchronisation" : "storage forecast unavailable";
  }
  const storeSub = ovLead + " · " + saverShortLabel(ovSaver);
  const storeTone = est.low_storage_stop || (ovFc && ovFc.reserve_first === true && ovReserveDays != null && ovReserveDays < 3) ? "red" : (ovFc && (ovFc.reserve_first === true || (ovTimeDays != null && ovTimeDays < 5)) || (dl != null && !ovFc && dl < 3)) ? "amber" : "";
  html += `<div class="stats mt16">
    ${statCard({ icon: "server", k: "Node Sync", v: esc(sync), s: "Height " + fmtN(n.height) + (peers != null ? " · " + peers + " peer" + (peers === 1 ? "" : "s") : ""), tone: syncTone(syncSt) })}
    ${statCard({ icon: "layers", k: "Staking Daemon", v: daemonTxt, s: ws.daemonPaused ? "paused for the running wallet operation — resumes automatically" : ws.staking ? (S.bonds ? S.bonds.count + " bonds · epoch " + (n.epoch != null ? n.epoch : "—") : "epoch " + (n.epoch != null ? n.epoch : "—")) + (ws.stakingLocked ? " · spending locked" : "") : "automatic attestations off", tone: ws.daemonPaused ? "amber" : ws.staking ? "blue" : "neutral" })}
    ${statCard({ icon: "users", k: "Voting Readiness", v: esc(voteTxt), s: esc(voteSub), tone: v.running ? (finalityActive ? "" : "violet") : "amber" })}
    ${statCard({ icon: "drive", k: "Storage", v: esc(storeTxt), s: fmtKb(y.storage_avail_kb) + " free · " + esc(storeSub), tone: storeTone })}
  </div>`;

  // CHARTS
  const hist = (S.history && S.history.points) || [];
  const chartMin = 3;
  // rewards chart
  const rdChart = rd.byEpoch || [];
  const hasRewards = rdChart.length > 0 && rdChart.some((e) => e.value > 0);
  S.charts["ovRewards"] = {
    kind: "bar",
    spec: {
      bars: rdChart.map((e) => ({ label: e.epoch === "?" ? "—" : "E" + e.epoch, value: e.value / ATOM })),
      fmt: (v) => (v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2)),
      showLabels: true,
    },
  };
  const rewLegend = `<span>${icon("gift", "sm")} ${rd.hasTransfers ? rd.staking.length + " attestation note" + (rd.staking.length === 1 ? "" : "s") : "unlock to load notes"}</span><span style="color:var(--fg-2);font-weight:600">Total ${rd.recorded != null ? fmtZ0(rd.recorded, 6) : "—"}</span>`;
  const rewEmpty = rd.hasTransfers ? `<b>No staking rewards recorded yet</b><span>Reward notes appear here after the staking daemon attests for an epoch and the claim is included in a block.</span>` : ws.unlocked ? `<span class="spinner"></span>Loading reward notes…` : `<b>Rewards locked</b><span>Unlock the wallet to load individual reward notes. Recorded total: ${rd.recorded != null ? fmtZ0(rd.recorded, 6) : "—"}.</span>`;
  let chartHtml = `<div class="grid g3 mt16" style="align-items:stretch">`;
  chartHtml += chartCard("ovRewards", "Staking Rewards (Confirmed)", "gift", "", hasRewards, rewEmpty, rewLegend, "");
  // storage chart: physical allocated growth first; logical file length kept as a separate series
  const spLog = hist.filter((p) => p && p.chain_logical != null && p.t != null);
  const spPhys = hist.filter((p) => p && p.chain_alloc != null && p.t != null);
  const sp = spPhys.length >= chartMin ? spPhys : spLog;
  const ovSeries = [];
  if (spPhys.length >= 2) ovSeries.push({ points: spPhys.map((p) => [p.t, p.chain_alloc / 1e9]), color: chartColors().em, fill: spLog.length < 2 });
  if (spLog.length >= 2) ovSeries.push({ points: spLog.map((p) => [p.t, p.chain_logical / 1e9]), color: chartColors().blue, fill: spPhys.length < 2 });
  S.charts["ovStorage"] = { kind: "line", spec: { series: ovSeries, leftFmt: (v) => v.toFixed(1) + " GB", zero: false } };
  const ovPg = saverGrowthPhysical(st, est, syncPhaseOv);
  const stLegend = `<span><i style="background:var(--emerald)"></i> Physical (GB)</span><span><i style="background:var(--blue,#5b9dff)"></i> Logical (GB)</span><span style="color:var(--fg-2);font-weight:600">${esc(ovPg.text)} · ${esc(ovPg.sub)}</span>`;
  chartHtml += chartCard("ovStorage", "Data Growth", "database", "", sp.length >= chartMin, `<span class="spinner"></span><span>Collecting storage data… (${sp.length}/${chartMin} samples)</span>`, stLegend, "");
  // system health chart
  const hs = hist.filter((p) => p && p.t != null && (p.cpu != null || p.bat_temp != null));
  const cpuPts = hist.filter((p) => p && p.cpu != null).map((p) => [p.t, p.cpu]);
  const tempPts = hist.filter((p) => p && p.bat_temp != null).map((p) => [p.t, p.bat_temp]);
  // WP2 C2 (F083/A7): on Android the CPU sample is z0d-only (one core = 100 % and can exceed
  // 100 %): the axis scales up instead of silently clipping the line. WP2 C2 review (G9): the
  // scaling is derived from the plotted history values themselves, so a > 100 % point is never
  // clipped even when the live source is null/unreported or device right now.
  const ovCpuZ0d = y.cpu_source === "z0d";
  const ovCpuMax = Math.max(100, Math.ceil(Math.max(0, ...cpuPts.map((p) => p[1])) / 100) * 100);
  S.charts["ovHealth"] = { kind: "line", spec: { series: [cpuPts.length >= 2 ? { points: cpuPts, color: chartColors().em, fill: true, axis: "left" } : null, tempPts.length >= 2 ? { points: tempPts, color: chartColors().amber, axis: "right" } : null].filter(Boolean), leftFmt: (v) => v.toFixed(0) + "%", rightFmt: (v) => v.toFixed(0) + "°", zero: true, leftMin: 0, leftMax: ovCpuMax } };
  const hLegend = `<span><i style="background:var(--emerald)"></i>${ovCpuZ0d ? "z0d CPU % (one core = 100 %)" : "CPU %"}</span><span><i style="background:var(--amber)"></i>Battery °C</span>`;
  chartHtml += chartCard("ovHealth", "System Health", "activity", "", hs.length >= chartMin && (cpuPts.length >= 2 || tempPts.length >= 2), `<span class="spinner"></span><span>Collecting system data… (${hs.length}/${chartMin} samples)</span>`, hLegend, "violet");
  chartHtml += `</div>`;
  html += chartHtml;

  // RECENT ACTIVITY + NETWORK & EPOCH
  const tr = filteredTransfersAll();
  const recent = tr.slice(0, 5);
  let actHtml;
  if (recent.length) {
    actHtml = `<div class="list">${recent.map((t) => txRowCompact(t)).join("")}</div>`;
  } else if (!ws.unlocked && ws.exists) {
    actHtml = `<div class="empty">${icon("lock")}<b>Wallet locked</b><span>Unlock the wallet to load recent wallet activity.</span><button class="btn btn-sm btn-soft" onclick="openTab('wallet')">Open wallet</button></div>`;
  } else if (!S.extra.transfers) {
    actHtml = `<div class="loading"><span class="spinner"></span>Loading activity…</div>`;
  } else {
    actHtml = `<div class="empty">${icon("activity")}<b>No wallet activity yet</b><span>Payments, bonds and reward notes will appear here.</span></div>`;
  }
  const eb = num(stake && stake.epoch_blocks) || 2880;
  const ep = n.epoch != null ? num(n.epoch) : null;
  const aw = stake && stake.attestation_window ? stake.attestation_window : null;
  const nextEpochIn = ep != null && n.height != null ? Math.max(0, (ep + 1) * eb - num(n.height)) : null;
  let winProg = "";
  if (aw && n.height != null) {
    const span = Math.max(1, aw.last_height - aw.first_height + 1);
    const done = clamp(num(n.height) - aw.first_height + 1, 0, span);
    winProg = `<div class="prog-wrap" style="margin:2px 0 8px"><div class="prog-meta"><span>Attestation window · epoch ${esc(String(aw.epoch))}</span><span>${fmtN(done)} / ${fmtN(span)} blocks (${Math.round((done / span) * 100)}%)</span></div><div class="prog"><i style="width:${(done / span) * 100}%"></i></div></div>`;
  }
  const finActive = f.mode && f.mode !== "none";
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("activity")}</div><h2>Recent Activity</h2><span class="sp"></span><button class="link-btn" onclick="openTab('wallet')">View all ${icon("chev-right", "sm")}</button></div>${actHtml}</div>
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("calendar")}</div><h2>Network &amp; Epoch</h2></div>
      ${winProg}
      <div class="rows tight">
        ${krow("Current epoch", ep != null ? `<b>${ep}</b> (${fmtN(eb)} blocks)` : "—")}
        ${krow("Attestation window", aw ? fmtN(aw.first_height) + " – " + fmtN(aw.last_height) : "—")}
        ${krow("Next epoch", ep != null ? `${ep + 1}${nextEpochIn != null ? " · in " + fmtN(nextEpochIn) + " blocks (~" + fmtCountdown(nextEpochIn * (num(n.block_target_seconds) || 30)) + ")" : ""}` : "—")}
        ${krow("Reward maturity", rewardMaturity() != null ? fmtN(rewardMaturity()) + " blocks" : "—")}
        ${krow("Unbond exit", stake && stake.unlock_lag_epochs != null ? stake.unlock_lag_epochs + " epochs after the request (E+" + (Number(stake.unlock_lag_epochs) + 1) + ")" : "—")}
        ${krow("Network finality", `<span class="chip ${finActive ? "ok" : "warn"}">${finActive ? "Active · " + esc(f.mode) : "Inactive (stake floor not met)"}</span>`)}
      </div>
      <div class="note mt8">Finality is a network-wide protocol state: when the stake floor is met, the voter votes automatically; finality votes pay no separate reward.</div>
    </div>
  </div>`;
  return html;
}
function hb(id, ic, k, v, sub, tone) {
  return `<div class="hb-item"><div class="hb-ic ${tone || ""}">${icon(ic)}</div><div style="min-width:0"><div class="hb-k">${esc(k)}</div><div class="hb-v">${v}</div><div class="hb-sub">${sub || ""}</div></div></div>`;
}
function holdings() {
  const ws = walletState();
  const b = S.extra.balance || (ws.wl && ws.wl.balance) || null;
  const bonds = S.bonds;
  const walletTotal = b ? num(b.balance) : null;
  const bonded = bonds ? bonds.total : null;
  const spendable = b ? num(b.unlocked) : null;
  const immature = b ? num(b.immature) : null;
  const confirming = b ? num(b.confirming) : null;
  const pendingOut = b ? num(b.pending_out) : null;
  const total = walletTotal != null && bonded != null ? walletTotal + bonded : null;
  const byRole = b && b.by_role ? b.by_role : null;
  return {
    b,
    walletTotal,
    bonded,
    total,
    spendable,
    immature,
    confirming,
    pendingOut,
    active: bonds ? bonds.active : null,
    pending: bonds ? bonds.pending : null,
    unbonding: bonds ? bonds.unbonding : null,
    bondsKnown: !!bonds,
    bonds: bonds,
    recorded: byRole ? num(byRole.staking) : null,
    miner: byRole ? num(byRole.miner) : null,
    received: byRole ? num(byRole.received) : null,
    stale: !S.extra.balance && !!(ws.wl && ws.wl.balance),
  };
}
/* Spendable ("available") amount shown in the Send and Stake dialogs: the official wallet
   balance's unlocked amount (payable_now as a fallback). Returns null when the balance is
   unknown, so the dialogs show "—" instead of an invented number. */
function availableAtoms() {
  const b = holdings().b;
  if (!b) return null;
  const u = b.unlocked != null ? num(b.unlocked) : null;
  if (u != null) return u;
  const p = b.payable_now != null ? num(b.payable_now) : null;
  return p != null ? p : null;
}
function availStripHtml(id) {
  const a = availableAtoms();
  return `<div class="avail-strip" id="${id}"><span class="as-k">${icon("wallet", "sm")}Available balance</span><span class="as-v"><b class="tnum" id="${id}Val">${a != null ? esc(fmtZ0(a, 8)) : "—"}</b><span class="as-s">spendable now</span></span></div>`;
}
function filteredTransfersAll() {
  const tr = (S.extra.transfers && S.extra.transfers.transfers) || [];
  return tr.slice().sort((a, b) => (num(b.height) || 0) - (num(a.height) || 0));
}
function txRowCompact(t) {
  const tr = (S.extra.transfers && S.extra.transfers.transfers) || [];
  const i = tr.indexOf(t);
  const m = txMeta(t);
  return `<button class="lrow click" onclick="openTxDetail(${i})" style="width:100%;background:none;border-left:0;border-right:0;border-top:0;color:var(--fg);text-align:left;border-radius:10px;font-family:inherit">
    <div class="lr-ic ${m.iconTone}">${icon(m.ic)}</div>
    <div class="lr-main"><div class="lr-t">${esc(m.title)}</div><div class="lr-s">${t.height != null ? "Block " + fmtN(t.height) : "pending"} · ${fmtN(t.confirmations)} confirmation${t.confirmations === 1 ? "" : "s"}${t.spent ? " · spent" : ""}</div></div>
    <div class="lr-right"><div class="lr-amt ${m.cls}">${m.sign}${esc(m.amountText)}</div><span class="chip ${m.toneS}">${esc(m.statusLabel)}</span></div>
  </button>`;
}

/* ------------------------------------------------------------------------------------------------
   12. Page helpers & WALLET view
   ------------------------------------------------------------------------------------------------ */
function pageHead(title, sub, actions) {
  return `<div class="page-head"><div class="ph-main"><h1>${esc(title)}</h1>${sub ? `<div class="ph-sub">${sub}</div>` : ""}</div>${actions ? `<div class="ph-actions">${actions}</div>` : ""}</div>`;
}
function walletStatusChip() {
  const ws = walletState();
  if (ws.mode === "voting-only") return `<span class="status-chip">${icon("shield-plain")}Voting-only</span>`;
  if (ws.starting) return `<span class="status-chip warn">${icon("layers")}<span>Starting automatic attestations…</span></span>`;
  if (ws.unlocked) {
    return `<div class="dropdown" data-menu><button class="status-chip ok" onclick="toggleMenu(event,'walMenu')" aria-haspopup="true">${icon("unlock")}<span>Wallet Unlocked</span>${icon("chev-down")}</button>
      <div class="menu hidden" id="walMenu">
        <button onclick="closeMenus();refreshWalletNow()">${icon("refresh")}Refresh balances</button>
        <button onclick="closeMenus();doLockSpending()">${icon("lock")}Lock spending${ws.staking ? " (keep staking)" : ""}</button>
        <div class="sep"></div>
        <button onclick="closeMenus();openAddressBook()">${icon("book")}Address book</button>
        <button onclick="closeMenus();openRecoverModal()">${icon("shield")}Backup &amp; recovery</button>
        <button onclick="closeMenus();openTab('settings','wallet')">${icon("settings")}Wallet settings</button>
      </div></div>`;
  }
  if (ws.daemonPaused) return `<span class="status-chip warn">${icon("layers")}<span>Paused — wallet operation in progress</span></span>`;
  if (ws.staking) return `<div class="dropdown" data-menu><button class="status-chip blue" onclick="toggleMenu(event,'walMenu')">${icon("layers")}<span>Staking active · spending locked</span>${icon("chev-down")}</button>
    <div class="menu hidden" id="walMenu"><button onclick="closeMenus();openUnlockModal()">${icon("unlock")}Unlock spending</button><button onclick="closeMenus();openTab('staking','overview')">${icon("layers")}Staking controls</button><button onclick="closeMenus();openAddressBook()">${icon("book")}Address book</button></div></div>`;
  return `<div class="dropdown" data-menu><button class="status-chip" onclick="toggleMenu(event,'walMenu')">${icon(ws.watchOnly ? "eye" : "lock")}<span>${ws.watchOnly ? "Watch-only · locked" : "Wallet locked"}</span>${icon("chev-down")}</button>
    <div class="menu hidden" id="walMenu"><button onclick="closeMenus();openUnlockModal()">${icon("unlock")}Unlock wallet</button><button onclick="closeMenus();openAddressBook()">${icon("book")}Address book</button><button onclick="closeMenus();openTab('settings','wallet')">${icon("settings")}Wallet settings</button></div></div>`;
}
function viewWallet() {
  const ws = walletState();
  const wl = ws.wl;
  const head = pageHead("Z0 Wallet", "Manage your Z0, send and receive payments, and view your transactions.", walletStatusChip());
  // v3.2.0: the guided recovery banner comes from the typed status only and is shown before any
  // other content/diagnostic on this screen.
  const headVj = head + vjBannerBlock("wallet");
  if (ws.mode === "voting-only") {
    return headVj + walletLockStripHtml() + `<div class="card"><div class="empty">${icon("shield-plain")}<b>Voting-only mode</b><span>This node runs without a wallet: no spending keys exist on this device. To create or import a wallet, choose <b>Full local wallet</b> in Settings → Wallet security.</span><button class="btn btn-primary" onclick="openTab('settings','wallet')">Open wallet settings</button></div></div>`;
  }
  if (!ws.exists && ws.mode === "external") {
    return headVj + walletLockStripHtml() + `<div class="banner info mb12">${icon("eye")}<div class="bn-body"><b>External (watch-only) wallet.</b> Spending keys stay on your signing wallet (for example on a PC). Import a view key exported there to see balances and history here; this device cannot send, stake or claim.</div></div>
      <div class="card"><div class="card-h"><div class="card-ic blue">${icon("eye")}</div><h2>Import a view key</h2></div>
        <div class="field"><label for="vk.text">View key (from <code>z0-wallet export-view-key --out viewkey.txt</code> on the signing wallet; <code>--full</code> also sees spends and derives subaddresses)</label><textarea id="vk.text" class="textarea mono" oninput="S.forms['vk.text']=this.value" placeholder="z0view…">${esc(S.forms["vk.text"] || "")}</textarea></div>
        <div class="frow mt12"><div class="field"><label for="vk.pass">New passphrase for the watch-only file (≥ 8 characters)</label><input id="vk.pass" class="input" type="password" oninput="S.forms['vk.pass']=this.value" value="${esc(S.forms["vk.pass"] || "")}"></div><div class="field"><label for="vk.pass2">Repeat passphrase</label><input id="vk.pass2" class="input" type="password" oninput="S.forms['vk.pass2']=this.value" value="${esc(S.forms["vk.pass2"] || "")}"></div></div>
        <div class="modal-foot" style="justify-content:flex-start"><button class="btn btn-primary" onclick="doCreateWatch()" ${ws.busy ? "disabled" : ""}>${icon("eye")}Import view key</button></div>
      </div>`;
  }
  if (!ws.exists) {
    return headVj + walletLockStripHtml() + `<div class="grid g2">
      <div class="card"><div class="card-h"><div class="card-ic">${icon("wallet")}</div><h2>Create a new wallet</h2></div>
        <div class="note mb12">A new 24-word recovery phrase is generated by the official <code>z0-wallet create</code> and shown <b>once</b>. Write it down on paper and store it offline. The wallet file is encrypted with your passphrase (Argon2id + AES-256-GCM).</div>
        <div class="frow"><div class="field"><label for="cw.pass">Wallet passphrase (≥ 8 characters)</label><input id="cw.pass" class="input" type="password" oninput="S.forms['cw.pass']=this.value" value="${esc(S.forms["cw.pass"] || "")}"></div><div class="field"><label for="cw.pass2">Repeat passphrase</label><input id="cw.pass2" class="input" type="password" oninput="S.forms['cw.pass2']=this.value" value="${esc(S.forms["cw.pass2"] || "")}"></div></div>
        <div class="modal-foot" style="justify-content:flex-start"><button class="btn btn-primary" onclick="doCreate()" ${ws.busy ? "disabled" : ""}>${icon("plus")}Create wallet</button></div>
      </div>
      <div class="card"><div class="card-h"><div class="card-ic blue">${icon("download")}</div><h2>Import an existing wallet</h2></div>
        <div class="field"><label for="rs.phrase">Recovery phrase (24 words, separated by spaces)</label><textarea id="rs.phrase" class="textarea mono" oninput="S.forms['rs.phrase']=this.value">${esc(S.forms["rs.phrase"] || "")}</textarea></div>
        <div class="frow mt8"><div class="field"><label for="rs.birthday">Birthday height (0 = scan from genesis)</label><input id="rs.birthday" class="input" inputmode="numeric" oninput="S.forms['rs.birthday']=this.value" value="${esc(S.forms["rs.birthday"] || "0")}"></div><div class="field"><label for="rs.pass">New passphrase for this tablet (≥ 8)</label><input id="rs.pass" class="input" type="password" oninput="S.forms['rs.pass']=this.value" value="${esc(S.forms["rs.pass"] || "")}"></div></div>
        <div class="rowf mt8"><button class="btn btn-blue" onclick="doRestorePhrase()" ${ws.busy ? "disabled" : ""}>${icon("rotate-ccw")}Restore from phrase</button></div>
        <div class="note mt12" style="border-top:1px solid var(--line);padding-top:10px"><b>Or from a backup file</b> (exported by <code>z0-wallet backup</code>) and its recovery key:</div>
        <div class="field mt8"><label for="rb.backup">Backup file content (JSON)</label><textarea id="rb.backup" class="textarea mono" oninput="S.forms['rb.backup']=this.value">${esc(S.forms["rb.backup"] || "")}</textarea></div>
        <div class="frow mt8"><div class="field"><label for="rb.key">Recovery key (hex)</label><input id="rb.key" class="input mono" oninput="S.forms['rb.key']=this.value" value="${esc(S.forms["rb.key"] || "")}"></div><div class="field"><label for="rb.pass">New passphrase for this tablet (≥ 8)</label><input id="rb.pass" class="input" type="password" oninput="S.forms['rb.pass']=this.value" value="${esc(S.forms["rb.pass"] || "")}"></div></div>
        <div class="rowf mt8"><button class="btn btn-blue" onclick="doRestoreBackup()" ${ws.busy ? "disabled" : ""}>${icon("rotate-ccw")}Restore from backup</button></div>
        <div class="note mt8">Restoring scans the chain from the birthday height with the local node; progress is shown in the operation dialog.</div>
      </div>
    </div>`;
  }

  // wallet exists
  const h = holdings();
  const unlocked = ws.unlocked;
  const snap = balanceSnapshot();
  // v3.2.0: while the wallet voting history is blocked the balance is shown as cached even when
  // the wallet is unlocked; after recovery it stays cached until a scan newer than recovery_at.
  const live = !!S.extra.balance && unlocked && !vjBalanceCached(ws);
  const addr = S.extra.addr || null;
  const long = addr ? addr.long_address || addr.address || "" : "";
  const shortA = addr ? addr.short_address || "" : "";
  const showAddr = long ? shortAddr(long, 10, 8) : null;
  const rd = rewardsData();
  let html = headVj;

  if (ws.stakingLocked) {
    html += `<div class="banner ok mb12">${icon("layers")}<div class="bn-body"><b>Automatic attestations are running — spending is locked.</b> The official staking daemon runs with restricted signing: it keeps only the staking keystore key (attest, not spend) and the wallet passphrase + hot wallet were wiped from memory. Attestations and claims continue; unlock below to send, stake or change bonds. <button class="link-btn" onclick="openTab('staking','overview')">Staking controls</button></div></div>`;
  } else if (!unlocked) {
    html += `<div class="banner info mb12">${icon("lock")}<div class="bn-body"><b>The wallet is encrypted and locked.</b> The node and voter keep running while the wallet is locked. Unlocking starts the official hot wallet session; auto-lock locks the spending session after ${wl.lock_minutes ? wl.lock_minutes + " minutes" : "never (disabled)"} idle.</div></div>`;
  }
  // The single informative progress card for a running wallet operation lives in #opDock (shown
  // on every page, preserved across navigation/refresh); no duplicate red warning is drawn here.
  html += walletSyncBanner(ws);

  // HERO
  const sy = walletSyncInfo(ws);
  const totalTxt = snap.watch ? (snap.live ? fmtAtomsZ0(snap.total) : "—") : h.total != null ? fmtZ0(h.total, 4) : "—";
  const recAt = wl.recovery_at != null;
  const recFresh = recAt && wl.balance_fresh_after_recovery === true;
  const vjBlocked = vjInProgress("wallet");
  // v3.2.0: with live balances while locked enabled the hero text comes from the read-only watch
  // snapshot (Live / Stale / Cached / Unavailable) instead of the locked => cached inference.
  const watchHeightTxt = snap.watch
    ? snap.live
      ? "Live balance — read-only full view key · scan height " + fmtN(snap.scanHeight) + " / node height " + fmtN(snap.nodeHeight) + (snap.spendingLocked ? " · spending locked" : "")
      : snap.state === "stale"
        ? "Balance stale — " + (snap.staleReason || snap.statusText || "catching up")
        : snap.state === "cached"
          ? "Cached snapshot — live balances while locked are off"
          : "Balance unavailable — " + (snap.staleReason || snap.statusText || "not available")
    : null;
  const heightTxt = !S.connected
    ? "Connection lost — wallet state unknown"
    : watchHeightTxt != null
      ? watchHeightTxt
      : vjBlocked
        ? "Balance shown as cached — automatic attestations are stopped and the voting history needs review"
        : recAt && !recFresh
          ? "Balance cached — refreshes at the next scan" + (h.b && h.b.height != null ? " (height " + fmtN(h.b.height) + ")" : "")
          : recFresh
            ? h.b && h.b.height != null
              ? "Verified on chain (height " + fmtN(h.b.height) + ") — scanned after recovery"
              : "Scanned after recovery"
            : sy.stale
              ? h.b && h.b.height != null
                ? "Balance stale — last updated at height " + fmtN(h.b.height)
                : "Balance may be stale — wallet sync is delayed"
              : !unlocked
                ? h.b && h.b.height != null
                  ? "Cached snapshot at height " + fmtN(h.b.height) + " · unlock to refresh"
                  : "Wallet locked — unlock to load balances"
                : h.b && h.b.height != null
                  ? "Verified on chain (height " + fmtN(h.b.height) + ")"
                  : "Waiting for the hot wallet…";
  const wHeroChip = snap.watch
    ? snap.live
      ? `<span class="chip ok" style="margin-left:4px">Live</span>`
      : snap.state === "unavailable"
        ? `<span class="chip bad" style="margin-left:4px">Unavailable</span>`
        : snap.state === "cached"
          ? `<span class="chip neutral" style="margin-left:4px">cached</span>`
          : ""
    : live ? "" : h.b ? `<span class="chip neutral" style="margin-left:4px">cached</span>` : "";
  html += `<div class="hero"><div class="hero-inner">
    <div class="hero-left">${heroRingHtml()}<div>
      <div class="hero-label">${icon("check-circle")} Total Holdings ${wHeroChip}${balanceStaleChip(ws)}</div>
      <div class="hero-total">${esc(totalTxt)}</div>
      <div class="hero-verified">${esc(heightTxt)}${!snap.watch && h.stale ? " · last synced snapshot" : ""}${ws.watchOnly ? " · watch-only" : ""}</div>
      <div class="hero-eye-text" id="eyeStateText" role="status">${esc(eyeStateTextNow())}</div>
    </div></div>
    <div class="hero-break">
      ${hb("", "wallet", "Spendable Balance", snap.watch ? (snap.live ? fmtAtomsZ0(snap.spendable) : "—") : h.spendable != null ? fmtZ0(h.spendable, 4) : "—", snap.watch ? (snap.live ? (snap.pendingOut ? "pending out " + fmtAtomsZ0(snap.pendingOut) : "available now") : "—") : h.pendingOut ? "pending out " + fmtZ0(h.pendingOut, 4) : "available now", "em")}
      ${hb("", "layers", "Bonded (Staked)", snap.watch ? (snap.live ? fmtAtomsZ0(snap.bonded) : "—") : h.bonded != null ? fmtZ0(h.bonded, 4) : "—", snap.watch ? (snap.live ? (snap.bondCount != null ? snap.bondCount + " bonds" : "bond count unavailable") : "—") : h.bondsKnown ? h.bonds.count + " bonds · " + h.bonds.list.filter((b) => b.status === "active").length + " active" : "unlock to refresh bonds", "blue")}
      ${hb("", "gift", "Immature Balance", snap.watch ? (snap.live ? fmtAtomsZ0(snap.immature) : "—") : h.immature != null ? fmtZ0(h.immature, 4) : "—", snap.watch ? (snap.live ? "rewards maturing" : "—") : h.recorded != null ? "incl. " + fmtZ0(h.recorded, 4) + " rewards" : "rewards maturing", "violet")}
    </div>
  </div>
  <div class="qa-grid five">
    <button class="btn btn-primary btn-lg" onclick="openSend()" ${ws.watchOnly ? 'disabled title="Watch-only wallets cannot send"' : (!unlocked ? 'title="Unlock the wallet to send"' : "")}>${icon("send")}Send Z0</button>
    <button class="btn btn-blue btn-lg" onclick="openReceive()">${icon("receive")}Receive Z0</button>
    <button class="btn btn-ghost btn-lg" onclick="openAddressModal()">${icon("qr")}My Address</button>
    <button class="btn btn-ghost btn-lg" onclick="scrollToId('txHistory')">${icon("activity")}Transactions</button>
    <div class="dropdown qa-more" data-menu style="display:flex"><button class="btn btn-ghost btn-lg btn-block" onclick="toggleMenu(event,'moreMenu')">${icon("more")}More ${icon("chev-down")}</button>
      <div class="menu hidden" id="moreMenu">
        <button onclick="closeMenus();doBackup()" ${!unlocked || ws.watchOnly ? "disabled" : ""}>${icon("download")}Export backup + recovery key</button>
        <button onclick="closeMenus();doShowPhrase()" ${!unlocked || ws.watchOnly ? "disabled" : ""}>${icon("key")}Show recovery phrase</button>
        <button onclick="closeMenus();doExportViewKey(false)" ${!unlocked ? "disabled" : ""}>${icon("eye")}Export view key</button>
        <button onclick="closeMenus();doExportViewKey(true)" ${!unlocked ? "disabled" : ""}>${icon("eye")}Export full view key</button>
        <div class="sep"></div>
        <button onclick="closeMenus();newAddressFlow()" ${!unlocked || ws.watchOnly ? "disabled" : ""}>${icon("plus")}New subaddress</button>
        <button onclick="closeMenus();openAddressBook()">${icon("book")}Address book</button>
        ${unlocked ? `<button onclick="closeMenus();doLockSpending()">${icon("lock")}Lock spending${ws.staking ? " (keep staking)" : ""}</button>` : `<button onclick="closeMenus();openUnlockModal()">${icon("unlock")}Unlock wallet</button>`}
      </div></div>
  </div></div>`;
  // v3.2.0: exact balance snapshot (same snapshot object as Overview, Staking and Rewards), the
  // spending lock text and the per-field sources. Shown locked and unlocked, before the early
  // return of the locked layout below.
  html += walletSnapshotHtml();
  const busyMsg = /wallet operation is running|try again shortly/i;
  if (S.walletErr && !busyMsg.test(S.walletErr)) html += `<div class="banner bad mt12">${icon("alert")}<div class="bn-body">${esc(S.walletErr)}</div></div>`;
  // v3.2.0: for the typed vote-journal blocker the guided banner above replaces the raw service
  // error text; every other wallet service error keeps its existing banner.
  if (wl.last_error && wl.last_error !== S.walletErr && !(ws.busy && busyMsg.test(wl.last_error)) && !vjRecoverable("wallet")) html += `<div class="banner bad mt12">${icon("alert")}<div class="bn-body"><b>Wallet service:</b> ${esc(wl.last_error)}</div></div>`;
  html += proverReadinessHtml(ws);
  if (vjActive("wallet")) html += `<div class="mt12">${vjStatusBlockHtml("wallet")}</div>`;

  if (!unlocked) {
    // unlock panel + cached address/security
    html += `<div class="split mt16">
      <div class="card"><div class="card-h"><div class="card-ic">${icon("unlock")}</div><h2>Unlock wallet</h2></div>
        <div class="field"><label for="wu.pass">Wallet passphrase</label><input id="wu.pass" class="input" type="password" autocomplete="current-password" oninput="S.forms['wu.pass']=this.value" value="${esc(S.forms["wu.pass"] || "")}" onkeydown="if(event.key==='Enter')doUnlock()"></div>
        <div class="rowf mt12"><button class="btn btn-primary" onclick="doUnlock()" ${ws.busy ? "disabled" : ""}>${icon("unlock")}Unlock wallet</button>
        ${nativeSealed() ? `<button class="btn btn-soft" onclick="deviceUnseal()">${icon("shield-plain")}Unlock with device lock</button><button class="btn btn-ghost btn-sm" onclick="forgetSealed()">Forget saved passphrase</button>` : nativeHas("sealPassphrase") && nativeDeviceSecure() ? "" : ""}</div>
        ${nativeSealed() ? `<div class="note mt8">${esc(vaultSavedNoteHtml())}</div>` : nativeHas("sealPassphrase") ? `<div class="note mt8">Tip: after unlocking you can save the passphrase sealed by an Android Keystore key bound to the device lock (saving asks for the device lock once)${nativeDeviceSecure() ? "" : " (set a device screen lock first)"}.</div>` : ""}
        ${wl.last_error && !vjRecoverable("wallet") ? `<div class="banner bad mt12">${icon("alert")}<div class="bn-body">${esc(wl.last_error)}</div></div>` : ""}
        <div class="note mt8">Provers: ${wl.prover_pa2 ? `<span class="ok">payment (pa2) ready</span>` : `<span class="warn">payment prover missing</span>`} · ${wl.prover_sa2 ? `<span class="ok">staking (sa2) ready</span>` : `<span class="warn">staking prover missing</span>`}${wl.prover_key_dir ? " · keys " + esc(wl.prover_key_dir) : ""}</div>
      </div>
      <div class="card"><div class="card-h"><div class="card-ic blue">${icon("shield")}</div><h2>Security &amp; backup</h2></div>
        ${krow("Encryption", "Argon2id + AES-256-GCM (official wallet file)")}
        ${krow("Auto-lock", wl.lock_minutes ? wl.lock_minutes + " min idle (spending session)" : "off")}
        ${krow("Last backup on this device", wl.last_backup_at ? fmtDay(wl.last_backup_at) : "none exported here yet")}
        ${krow("Voter pairing", wl.has_voter_pairing ? `<span class="chip ok">paired</span>` : `<span class="chip neutral">not paired</span>`)}
        <div class="rowf mt12"><button class="btn btn-ghost" onclick="openRecoverModal()">${icon("shield")}Recovery options</button></div>
      </div>
    </div>`;
    // cached history/address unavailable
    html += `<div class="card mt16" id="txHistory"><div class="card-h"><div class="card-ic">${icon("activity")}</div><h2>Transaction History</h2></div><div class="empty">${icon("lock")}<b>Unlock the wallet to load transactions</b><span>History, address and QR code are read from the official hot wallet session.</span><button class="btn btn-soft btn-sm" onclick="openUnlockModal()">Unlock wallet</button></div></div>`;
    return html;
  }

  // security & backup card + address card
  const backupTxt = wl.last_backup_at ? "Last backup on this device: " + fmtDay(wl.last_backup_at) : "No backup exported on this device yet";
  html += `<div class="split-even mt16">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("qr")}</div><h2>Wallet Address</h2><span class="sp"></span><button class="link-btn" onclick="openAddressModal()">Expand ${icon("external", "sm")}</button></div>
      <div class="rowf"><div class="addr-chip" style="flex:1"><span class="a">${esc(showAddr || "loading address…")}</span>${long ? `<button class="icon-mini" title="Copy full address" aria-label="Copy full address" onclick="copyText(this.dataset.v)" data-v="${esc(long)}">${icon("copy")}</button>` : ""}</div><button class="btn btn-soft btn-sm" onclick="openReceive()">${icon("qr")}QR</button></div>
      <div class="note mt8">${shortA ? `Short address: <span class="mono">${esc(shortAddr(shortA, 14, 10))}</span> · ${esc(addr.short_state || "unknown")}${addr.short_registered === "True" ? " · registered" : ""} · ` : ""}Payments are private; share the full address or a <code>z0:</code> request.</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("shield")}</div><h2>Security &amp; Backup</h2></div>
      <div class="rowf"><span class="chip ok">${icon("check")}Encrypted (AES-256-GCM)</span><span class="chip neutral">${esc(backupTxt)}</span>${nativeSealed() ? `<span class="chip ok">${icon("shield-plain")}Device lock saved</span>` : ""}</div>
      <div class="note mt8">Backups export an encrypted file plus a 32-byte recovery key; both are shown once and deleted from the dashboard. Keep them offline and separate.</div>
      <div class="rowf mt12"><button class="btn btn-primary" onclick="doBackup()" ${ws.watchOnly ? "disabled" : ""}>${icon("download")}Backup</button><button class="btn btn-ghost" onclick="openRecoverModal()">${icon("rotate-ccw")}Recover</button><button class="btn btn-ghost" onclick="doShowPhrase()" ${ws.watchOnly ? "disabled" : ""}>${icon("key")}Recovery phrase</button></div>
    </div>
  </div>`;

  // TRANSACTION HISTORY
  const list = filteredTransfers();
  const all = (S.extra.transfers && S.extra.transfers.transfers) || [];
  const chips = [
    ["all", "All"],
    ["in", "Received"],
    ["out", "Sent"],
    ["rewards", "Rewards"],
    ["staking", "Staking"],
  ];
  const rowsHtml = list.length ? list.map(txRowHtml).join("") : `<div class="empty">${icon("activity")}<b>No transactions match</b><span>${all.length ? "Try another filter or clear the search." : "Payments, bonds and reward notes will appear here."}</span></div>`;
  html += `<div class="card mt16" id="txHistory">
    <div class="card-h"><div class="card-ic">${icon("activity")}</div><h2>Transaction History</h2><span class="card-sub">${all.length} record${all.length === 1 ? "" : "s"}${S.extra.transfers && S.extra.transfers.height != null ? " · synced to height " + fmtN(S.extra.transfers.height) : ""}</span><span class="sp"></span>
      <button class="btn btn-ghost btn-sm" onclick="refreshWalletNow()" title="Refresh from the hot wallet">${icon("refresh")}Refresh</button></div>
    <div class="rowf mb12" style="gap:8px">
      <div class="rowf" style="gap:6px">${chips.map(([k, l]) => `<button class="chip chip-btn ${S.filters.tx === k ? "on" : ""}" onclick="S.filters.tx='${k}';renderView(true)">${esc(l)}</button>`).join("")}</div>
      <span class="sp"></span>
      <input class="input" style="max-width:210px;min-height:36px;padding:6px 10px" placeholder="Search address, label, block…" aria-label="Search transactions" value="${esc(S.filters.txq || "")}" oninput="S.filters.txq=this.value;renderView(true)">
      <select class="select" style="max-width:150px;min-height:36px;padding:6px 30px 6px 10px" aria-label="Time range" onchange="S.filters.txRange=this.value;renderView(true)">
        <option value="all" ${S.filters.txRange === "all" ? "selected" : ""}>All time</option>
        <option value="24h" ${S.filters.txRange === "24h" ? "selected" : ""}>Last 24 h</option>
        <option value="7d" ${S.filters.txRange === "7d" ? "selected" : ""}>Last 7 days</option>
      </select>
    </div>
    <div class="tx-head"><span>Type</span><span class="r">Amount</span><span class="r">Confs</span><span>Status</span><span>Date &amp; time (≈)</span></div>
    <div class="tx-list">${rowsHtml}</div>
    <div class="note mt8">Times are estimated from the block height at the network's ${esc(String(num(S.status.node && S.status.node.block_target_seconds) || 30))} s target. Confirmations = tip − block height + 1. <b>Safe</b>: final or ${esc(String((S.extra.transfers && S.extra.transfers.credit_depth) || 40))} confirmations deep; <b>Final</b>: finalized by finality.</div>
  </div>`;

  // ADDRESS BOOK + MY ADDRESSES
  const book = S.addrBook || [];
  const bookHtml = book.length
    ? `<div class="list">${book.slice(0, 4).map((c) => `<div class="lrow"><div class="lr-ic neutral">${icon("user")}</div><div class="lr-main"><div class="lr-t">${esc(c.label)}</div><div class="lr-s mono">${esc(shortAddr(c.address, 12, 8))}</div></div><div class="lr-right"><button class="icon-mini" title="Copy address" aria-label="Copy address" onclick="copyText(this.dataset.v)" data-v="${esc(c.address)}">${icon("copy")}</button></div></div>`).join("")}</div>`
    : `<div class="empty">${icon("book")}<b>No saved contacts</b><span>Save the people or services you pay often, then pick them by name in Send.</span></div>`;
  const subaddrs = (S.extra.addrs && S.extra.addrs.addresses) || [];
  const subHtml = subaddrs.length
    ? `<div class="table-wrap"><table class="tbl"><thead><tr><th>#</th><th>Label</th><th>Address</th><th class="num">Balance</th><th></th></tr></thead><tbody>${subaddrs.map((a) => `<tr><td>${esc(String(a.index))}</td><td>${esc(a.label || "—")}</td><td class="mono" style="font-size:11.5px">${esc(shortAddr(a.address || "", 12, 8))}</td><td class="num">${esc(fmtZ0(a.balance, 2))}</td><td class="num"><button class="icon-mini" title="Copy address" aria-label="Copy address" onclick="copyText(this.dataset.v)" data-v="${esc(a.address || "")}">${icon("copy")}</button></td></tr>`).join("")}</tbody></table></div>`
    : `<div class="loading"><span class="spinner"></span>Loading addresses…</div>`;
  html += `<div class="split-even mt16">
    <div class="card"><div class="card-h"><div class="card-ic violet">${icon("book")}</div><h2>Address Book</h2><span class="sp"></span><button class="btn btn-soft btn-sm" onclick="openAddressBook()">${icon("plus")}Manage</button></div>${bookHtml}</div>
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("wallet")}</div><h2>My Addresses</h2><span class="sp"></span><button class="btn btn-ghost btn-sm" onclick="newAddressFlow()" ${ws.watchOnly ? "disabled" : ""}>${icon("plus")}New subaddress</button></div>${subHtml}<div class="note mt8">Subaddresses let one wallet hand out a different address per payer; funds land in the same balance.</div></div>
  </div>`;
  return html;
}

/* ------------------------------------------------------------------------------------------------
   13. Wallet actions: unlock / lock / refresh / QR / send / address / tx / address book / recovery
   ------------------------------------------------------------------------------------------------ */
async function doUnlock() {
  const pass = S.forms["wu.pass"] || "";
  if (pass.length < 8) {
    toast("Enter the wallet passphrase (at least 8 characters)", "bad");
    return;
  }
  try {
    await postJ("/api/wallet/unlock", { passphrase: pass });
    S.forms["wu.pass"] = "";
    S.freshUntil = Date.now() / 1000 + 120;
    toast("Wallet unlocked", "ok");
    await refreshStatus(true);
    openOverlay(`<div style="text-align:center;padding:12px"><span class="spinner lg"></span><div class="note mt8">Loading balances from the hot wallet…</div></div>`, "narrow");
    setTimeout(closeOverlay, 400);
    await ensureNodeData();
    await ensureWallet(true);
    await ensureBonds(false);
    renderView(true);
    if (nativeHas("sealPassphrase") && nativeDeviceSecure() && (!nativeSealed() || nativeSealedFormat() === "v1")) {
      confirmDlg({
        title: "Remember passphrase",
        icon: "shield",
        body: (nativeSealed() && nativeSealedFormat() === "v1") ? VAULT_V1_SAVE_AGAIN : "Save the wallet passphrase sealed by an Android Keystore key bound to the device lock? Saving asks for your device lock (PIN, pattern, password or biometric) once; unlocking with the saved passphrase then needs a device-lock confirmation right before each unseal, and changing the screen lock invalidates the saved passphrase (just enter the passphrase again and save it — the wallet file is unaffected). You can remove it in Settings → Wallet security.",
        confirmText: "Save securely",
        cancelText: "Not now",
      }).then((ok) => {
        if (ok && window.Z0Native) {
          try {
            Z0Native.sealPassphrase(pass);
          } catch (e) {}
        }
      });
    }
  } catch (e) {
    toast(e.message, "bad");
    refreshStatus(false);
  }
}
function openUnlockModal() {
  const ws = walletState();
  const wl = ws.wl;
  openOverlay(
    `${modalHead("Unlock wallet", "unlock", "The passphrase stays in memory only while the spending session is unlocked; it is never written to disk or logged.")}
     <div class="modal-body">
       <div class="field"><label for="umPass">Wallet passphrase</label><input id="umPass" class="input" type="password" autocomplete="current-password" onkeydown="if(event.key==='Enter')window.__unlockModal()"></div>
       <div class="note" id="umErr" style="color:var(--red);min-height:18px;margin-top:8px"></div>
       <div class="note">${wl.lock_minutes ? "Auto-lock after " + wl.lock_minutes + " idle minutes (spending session only)." : "Auto-lock is off."}</div>
     </div>
     <div class="modal-foot">${nativeSealed() ? `<button class="btn btn-soft" onclick="closeOverlay();deviceUnseal()">${icon("shield-plain")}Use device lock</button>` : ""}<span class="sp"></span><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><button class="btn btn-primary" onclick="window.__unlockModal()">${icon("unlock")}Unlock</button></div>`,
    "narrow"
  );
  window.__unlockModal = async () => {
    const pass = ($("umPass") || {}).value || "";
    if (pass.length < 8) {
      $("umErr").textContent = "Enter the wallet passphrase.";
      return;
    }
    try {
      await postJ("/api/wallet/unlock", { passphrase: pass });
      S.freshUntil = Date.now() / 1000 + 120;
      closeOverlay();
      toast("Wallet unlocked", "ok");
      S.forms["wu.pass"] = "";
      await refreshStatus(true);
      await ensureWallet(true);
      await ensureBonds(false);
      renderView(true);
    } catch (e) {
      if ($("umErr")) $("umErr").textContent = e.message;
    }
  };
}
async function doLockSpending() {
  const ws = walletState();
  const msg = ws.staking
    ? "Lock the spending session now? Automatic attestations keep running with the restricted staking key; you will need the passphrase again to send, stake or change bonds."
    : "Lock the spending session? The hot wallet stops and the passphrase is wiped from memory.";
  const ok = await confirmDlg({ title: "Lock wallet", icon: "lock", body: esc(msg), confirmText: "Lock", cancelText: "Cancel" });
  if (!ok) return;
  try {
    const r = await postJ("/api/wallet/lock", {});
    S.extra = {};
    S.walletAt = 0;
    toast(r && r.daemon_running ? "Spending locked — staking daemon keeps running" : "Wallet locked", "ok");
    await refreshStatus(true);
    renderView(true);
  } catch (e) {
    toast(e.message, "bad");
  }
}
let statusSeq = 0;
async function refreshStatus(force) {
  const seq = ++statusSeq;
  try {
    const r = await fetch("/api/status");
    if (seq !== statusSeq) return; // a newer request superseded this one
    if (r.status === 401) {
      // Session expired: keep the eye closed and reload to the sign-in page.
      S.connected = false;
      syncWalletEye();
      location.reload();
      return;
    }
    const txt = await r.text();
    if (seq !== statusSeq) return;
    const j = JSON.parse(txt);
    if (seq !== statusSeq) return; // ignore out-of-order responses
    // A server-confirmed lock, wallet removal or mode change discards the live client cache so
    // a locked wallet never shows data fetched while unlocked as if it were current.
    const prevW = (S.status && S.status.wallet) || {};
    const wlNext = j.wallet || {};
    if ((prevW.unlocked || prevW.wallet_exists) && (!wlNext.unlocked || !wlNext.wallet_exists || wlNext.mode === "voting-only")) {
      S.extra = {};
      S.walletAt = 0;
      S.walletErr = null;
    }
    S.status = j;
    S.statusAt = Date.now();
    S.connected = true;
    if (j.perf && typeof j.perf === "object") {
      const next = { profile: j.perf.profile || "auto", poll_secs: j.perf.poll_secs != null ? j.perf.poll_secs : null, reduce_anim: !!j.perf.reduce_anim, miner_max_workers: j.perf.miner_max_workers != null ? j.perf.miner_max_workers : null };
      if (JSON.stringify(next) !== JSON.stringify(S.perf || {})) {
        S.perf = next;
        applyPerf();
      }
    }
    // v3.2.0: optional read-only snapshot / autostake / alerts endpoints (tolerant: absent
    // endpoints fall back to off/none so older backends and fixture selftests keep working).
    let auxChanged = false;
    try {
      auxChanged = await refreshAuxStatus(j);
    } catch (e) {
      auxChanged = false;
    }
    if (seq !== statusSeq) return;
    renderChrome();
    checkAlerts(j);
    if (txt !== S.lastStatusRaw || force || auxChanged) {
      S.lastStatusRaw = txt;
      renderView(!!force);
    }
    opRenderDock();
    syncWalletEye();
  } catch (e) {
    if (seq !== statusSeq) return; // a stale failure must not close a newer confirmed state
    S.connected = false;
    renderChrome();
    renderView(false);
    syncWalletEye();
  }
}
async function refreshWalletNow() {
  const r = await ensureWallet(true);
  const ws = walletState();
  if (!r || !r.ok) {
    const msg = !ws.unlocked || (r && r.skipped === "locked")
      ? "Wallet is locked — unlock it to refresh balances"
      : ws.starting
        ? "The staking daemon is starting — balances not refreshed"
        : r && r.skipped === "busy"
          ? "A wallet operation is running — balances not refreshed"
          : "Balances could not be refreshed: " + ((r && r.error) || "wallet did not answer");
    toast(msg, r && r.skipped ? "info" : "bad", 3200);
    renderView(false);
    return;
  }
  const b = await ensureBonds(true);
  if (b && b.ok === false) toast("Balances refreshed; bond list not refreshed", "info", 2200);
  else toast("Balances refreshed", "ok", 1600);
}
function scrollToId(id) {
  const el = $(id);
  if (el) el.scrollIntoView({ behavior: "smooth", block: "start" });
}
async function showQrEl(text, byte, target) {
  const el = $(target);
  if (!el) return;
  try {
    const r = await postJ("/api/qr", { text, byte: !!byte });
    el.innerHTML = `<div class="qr-box">${r.svg}</div>`;
  } catch (e) {
    el.innerHTML = `<div class="empty">${icon("alert")}<span>${esc(e.message)}</span></div>`;
  }
}
function openReceive() {
  const ws = walletState();
  const addr = S.extra.addr || null;
  const long = addr ? addr.long_address || addr.address || "" : "";
  const shortA = addr ? addr.short_address || "" : "";
  openOverlay(
    `${modalHead("Receive Z0", "qr", "Share your address or a <code>z0:</code> payment request. Payments are private: outputs are always two (payment + change).")}
     <div class="split-even">
       <div style="text-align:center"><div id="rcvQr">${long ? `<div class="loading"><span class="spinner"></span>Generating QR…</div>` : `<div class="empty">${icon("lock")}<b>Address locked</b><span>${ws.unlocked ? "Loading address…" : "Unlock the wallet to show your address QR."}</span></div>`}</div></div>
       <div>
         ${long ? `<div class="field"><label>Primary address (short)</label><div class="addr-chip"><span class="a">${esc(shortAddr(long, 12, 8))}</span><button class="icon-mini" title="Copy full address" aria-label="Copy full address" onclick="copyText(this.dataset.v)" data-v="${esc(long)}">${icon("copy")}</button><button class="icon-mini" title="Show full address" aria-label="Show full address" onclick="openAddressModal()">${icon("external")}</button></div></div>` : ""}
         ${shortA ? `<div class="note mt8">Short address: <span class="mono">${esc(shortAddr(shortA, 16, 10))}</span> · ${esc(addr.short_state || "")}</div>` : ""}
         <div class="field mt12"><label for="rq.amt">Amount (Z0, optional)</label><input id="rq.amt" class="input" inputmode="decimal" oninput="S.forms['rq.amt']=this.value" value="${esc(S.forms["rq.amt"] || "")}" placeholder="0.0"></div>
         <div class="frow mt8"><div class="field"><label for="rq.label">Label (optional)</label><input id="rq.label" class="input" oninput="S.forms['rq.label']=this.value" value="${esc(S.forms["rq.label"] || "")}"></div><div class="field"><label for="rq.msg">Message (optional)</label><input id="rq.msg" class="input" oninput="S.forms['rq.msg']=this.value" value="${esc(S.forms["rq.msg"] || "")}"></div></div>
         <div class="rowf mt12"><button class="btn btn-blue" onclick="makeRequestQr()" ${long ? "" : "disabled"}>${icon("qr")}QR with amount / label</button><button class="btn btn-ghost" onclick="showQrEl((S.extra.addr&&(S.extra.addr.long_address||S.extra.addr.address))||'',false,'rcvQr')" ${long ? "" : "disabled"}>${icon("qr")}Address only</button></div>
       </div>
     </div>`,
    "wide"
  );
  if (long) showQrEl(long, false, "rcvQr");
}
function makeRequestQr() {
  const addr = S.extra.addr && (S.extra.addr.long_address || S.extra.addr.address);
  if (!addr) {
    toast("Unlock the wallet to build a payment request", "bad");
    return;
  }
  let u = "z0:" + addr;
  const p = [];
  const amt = String(S.forms["rq.amt"] || "").trim();
  if (amt) {
    if (!/^\d+(\.\d{1,8})?$/.test(amt) || parseFloat(amt) <= 0) {
      toast("Amount must be a positive Z0 number with up to 8 decimals", "bad");
      return;
    }
    p.push("amount=" + amt);
  }
  const lb = String(S.forms["rq.label"] || "").trim();
  if (lb) p.push("label=" + encodeURIComponent(lb));
  const ms = String(S.forms["rq.msg"] || "").trim();
  if (ms) p.push("message=" + encodeURIComponent(ms));
  if (p.length) u += "?" + p.join("&");
  showQrEl(u, true, "rcvQr");
}
function openAddressModal() {
  const addr = S.extra.addr || null;
  const long = addr ? addr.long_address || addr.address || "" : "";
  const shortA = addr ? addr.short_address || "" : "";
  const subaddrs = (S.extra.addrs && S.extra.addrs.addresses) || [];
  openOverlay(
    `${modalHead("My address", "qr", "Your full primary address can be long (it encodes the view key hash and checksum). Share it in full, or use the short payable address once registered.")}
     <div class="modal-body">
       <div id="addrView">
       ${long ? `<div class="field"><label>Full primary address</label><pre class="code" id="addrFull">${esc(long)}</pre><div class="rowf"><button class="btn btn-soft btn-sm" id="addrCopyFull" onclick="copyText(document.getElementById('addrFull').textContent,'Full address copied')">${icon("copy")}Copy full address</button><button class="btn btn-ghost btn-sm" id="addrShowQr" onclick="addrToggleQr(true)">${icon("qr")}Show full QR code</button></div></div>
       ${shortA ? `<div class="rows tight mt12">${krow("Short address", `<span class="mono" id="addrShort">${esc(shortA)}</span> <button class="btn btn-soft btn-sm" id="addrCopyShort" title="Copy the short payable address" onclick="copyText(this.dataset.v,'Short address copied')" data-v="${esc(shortA)}">${icon("copy")}Copy short address</button>`)}${krow("State", esc(addr.short_state || "—") + (addr.short_registered === "True" ? " · registered" : ""))}</div>` : ""}` : `<div class="empty">${icon("lock")}<b>Address unavailable</b><span>Unlock the wallet to read your address from the hot wallet.</span></div>`}
       ${subaddrs.length ? `<h3 style="font-size:13px;margin:14px 0 6px">Subaddresses</h3><div class="table-wrap"><table class="tbl"><thead><tr><th>#</th><th>Label</th><th>Address (short)</th><th class="num">Balance</th><th></th></tr></thead><tbody>${subaddrs.map((a) => `<tr><td>${esc(String(a.index))}</td><td>${esc(a.label || "—")}</td><td class="mono" style="font-size:11.5px">${esc(shortAddr(a.address || "", 12, 8))}</td><td class="num">${esc(fmtZ0(a.balance, 2))}</td><td class="num"><button class="icon-mini" title="Copy" aria-label="Copy" onclick="copyText(this.dataset.v)" data-v="${esc(a.address || "")}">${icon("copy")}</button></td></tr>`).join("")}</tbody></table></div>` : ""}
       </div>
       <div id="addrQrView" style="display:none;text-align:center">
         <div class="don-label" style="text-align:center">Full QR code</div>
         <div id="addrQrBox" class="mt8" style="display:inline-block;cursor:pointer" title="Click the QR code to close it and go back to My address" onclick="addrToggleQr(false)"><div class="loading"><span class="spinner"></span>Generating QR…</div></div>
         <div class="note mt12">Full primary address — scan with a Z0 wallet to receive. Click the QR code, or the button below, to close it and go back to My address.</div>
         <div class="rowf mt12" style="justify-content:center"><button class="btn btn-primary" id="addrHideQr" onclick="addrToggleQr(false)">${icon("chev-left")}Hide QR · back to My address</button></div>
       </div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Close</button></div>`,
    "wide"
  );
}
/* Toggle the "Full QR code" view inside the My address modal: show the full primary
   address as a QR (the modal title becomes "Full QR code"), and close it again — by the
   Hide QR button or by clicking the QR code itself — back to the My address view. */
function addrToggleQr(show) {
  const addr = S.extra.addr || null;
  const long = addr ? addr.long_address || addr.address || "" : "";
  const av = $("addrView");
  const qv = $("addrQrView");
  if (!av || !qv || !long) return;
  const modal = qv.closest ? qv.closest(".modal") : null;
  const title = modal ? modal.querySelector(".modal-h h2") : null;
  if (show) {
    av.style.display = "none";
    qv.style.display = "";
    if (title) title.textContent = "Full QR code";
    const box = $("addrQrBox");
    if (box) box.innerHTML = `<div class="loading"><span class="spinner"></span>Generating QR…</div>`;
    showQrEl(long, false, "addrQrBox");
  } else {
    qv.style.display = "none";
    av.style.display = "";
    if (title) title.textContent = "My address";
    const box = $("addrQrBox");
    if (box) box.innerHTML = "";
  }
}
function resolveRecipient(to) {
  const t = String(to || "").trim();
  if (!t) return "";
  const book = S.addrBook || [];
  const hit = book.find((c) => c.label.toLowerCase() === t.toLowerCase());
  return hit ? hit.address : t;
}
function sendFormSnapshot() {
  return {
    to: resolveRecipient(String(S.forms["sd.to"] || "").trim()),
    amount: String(S.forms["sd.amount"] || "").trim(),
    fee: S.forms["sd.fee"] || "normal",
    max_inputs: String(S.forms["sd.maxin"] || "").trim(),
  };
}
function sendPreviewMatches() {
  const p = S.sendPreview;
  if (!p || !p.ok) return false;
  const f = sendFormSnapshot();
  return !!f.to && f.to === p.to && f.amount === p.amount && f.fee === p.fee && f.max_inputs === (p.max_inputs || "");
}
function sendConfirmInfo(ws) {
  if (!ws || !ws.unlocked) return { disabled: true, reason: "Wallet locked — unlock it to send. The spendable balance shown is a cached snapshot.", title: "Unlock the wallet first" };
  if (ws.watchOnly) return { disabled: true, reason: "Watch-only wallets cannot sign or send payments.", title: "Watch-only wallet" };
  if (ws.busy) return { disabled: true, reason: "A wallet operation is already running" + (ws.wl && ws.wl.busy_name ? " (" + ws.wl.busy_name + ")" : "") + " — wait for it to finish, then preview again.", title: "Wallet busy" };
  const p = S.sendPreview;
  if (!p && S.sendPreviewStale) return { disabled: true, reason: "Inputs changed since the preview — run Preview (dry run) again before confirming.", title: "Preview is out of date" };
  if (!p) return { disabled: true, reason: "Run Preview (dry run) first. Confirm & send stays disabled until the preview succeeds so nothing is sent blindly.", title: "Preview required" };
  if (!p.ok) return { disabled: true, reason: "Preview failed: " + (p.err || "check the recipient and amount") + " Fix the input and run Preview again.", title: "Preview failed" };
  if (!sendPreviewMatches()) return { disabled: true, reason: "Recipient, amount, fee or max inputs changed since the preview — run Preview (dry run) again before confirming.", title: "Preview is out of date" };
  return { disabled: false, reason: "Preview ready. Confirm & send asks you to confirm again; if the 2-minute passphrase window has expired you will be asked to re-enter your passphrase (or use device lock).", title: "Send the previewed payment" };
}
function refreshSendState() {
  const ws = walletState();
  const info = sendConfirmInfo(ws);
  const go = $("sendGoBtn");
  if (go) {
    go.disabled = info.disabled;
    go.title = info.title || "";
  }
  const note = $("sendConfirmNote");
  if (note) note.textContent = info.reason;
}
function onSendInput() {
  const had = !!S.sendPreview;
  S.sendPreview = null;
  S.sendPreviewStale = had || !!S.sendPreviewStale;
  const box = $("sendPreviewBox");
  if (box && had) box.innerHTML = `<div class="note">Inputs changed — run Preview (dry run) again before confirming.</div>`;
  refreshSendState();
}
function openSend() {
  const ws = walletState();
  if (ws.watchOnly) {
    toast("Watch-only wallets cannot send. Use your signing wallet.", "bad");
    return;
  }
  if (!ws.unlocked) {
    toast("Unlock the wallet to send — the balance shown is a cached snapshot.", "info");
    openUnlockModal();
    return;
  }
  if (S.sendPreview && !sendPreviewMatches() && S.sendPreview.ok) {
    S.sendPreview = null;
    S.sendPreviewStale = true;
  }
  const p = S.sendPreview;
  const info = sendConfirmInfo(ws);
  const book = S.addrBook || [];
  const fee = S.forms["sd.fee"] || "normal";
  openOverlay(
    `${modalHead("Send Z0", "send", "Payments are private zero-knowledge proofs built with the payment prover on this device. Proving takes minutes on the tablet CPU; a broadcast payment is final.")}
     <div class="modal-body">
       ${availStripHtml("sendAvail")}
       <div class="field"><label for="sd.to">Recipient address, <code>z0:</code> link, or saved contact</label>
         <div class="input-group"><input id="sd.to" class="input mono" oninput="S.forms['sd.to']=this.value;onSendInput()" value="${esc(S.forms["sd.to"] || "")}" placeholder="z0…" autocomplete="off">${nativeScanAvail() ? `<button class="btn btn-ghost btn-icon" title="Scan QR code" onclick="scanTo('sd.to')">${icon("qr")}</button>` : ""}</div></div>
       ${book.length ? `<div class="field mt8"><label for="sd.book">Saved contacts</label><select id="sd.book" class="select" onchange="if(this.value){S.forms['sd.to']=this.value;S.sendPreview=null;renderSendModal()}"><option value="">Choose a contact…</option>${book.map((c) => `<option value="${esc(c.address)}">${esc(c.label)} · ${esc(shortAddr(c.address, 10, 6))}</option>`).join("")}</select></div>` : ""}
       <div class="frow mt12"><div class="field"><label for="sd.amount">Amount (Z0)</label><input id="sd.amount" class="input" inputmode="decimal" oninput="S.forms['sd.amount']=this.value;onSendInput()" value="${esc(S.forms["sd.amount"] || "")}" placeholder="0.0"></div>
         <div class="field"><label for="sd.fee">Fee</label><select id="sd.fee" class="select" onchange="S.forms['sd.fee']=this.value;onSendInput()"><option value="low" ${fee === "low" ? "selected" : ""}>low · 0.00001 Z0</option><option value="normal" ${fee === "normal" ? "selected" : ""}>normal · 0.0001 Z0</option><option value="high" ${fee === "high" ? "selected" : ""}>high · 0.001 Z0</option><option value="zero" ${fee === "zero" ? "selected" : ""}>zero (may be refused)</option></select></div></div>
       <div class="frow mt12"><div class="field"><label for="sd.maxin">Max inputs (optional, 1–8)</label><input id="sd.maxin" class="input" inputmode="numeric" oninput="S.forms['sd.maxin']=this.value;onSendInput()" value="${esc(S.forms["sd.maxin"] || "")}" placeholder="default 2"></div><div class="note" style="align-self:end;padding-bottom:10px">Outputs are always 2 (payment + change). Prover: <code>pa2-prover</code> on CPU. The fee shown in the preview is the full fee including the chain fee floor.</div></div>
       <div id="sendPreviewBox" class="mt12">${p ? sendPreviewHtml(p) : `<div class="note">No preview yet — enter the recipient and amount, then choose Preview (dry run).</div>`}</div>
       <div class="note mt8" id="sendConfirmNote">${esc(info.reason)}</div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><span class="sp"></span><button class="btn btn-ghost" id="sendPrevBtn" onclick="previewSend()" ${ws.busy ? 'disabled title="Another wallet operation is running"' : ""}>${icon("eye")}Preview (dry run)</button><button class="btn btn-primary" id="sendGoBtn" onclick="confirmSend()" ${info.disabled ? "disabled" : ""} title="${esc(info.title || "")}">${icon("send")}Confirm &amp; send…</button></div>`,
    "wide"
  );
}
function sendPreviewHtml(p) {
  const locked = !p.ok && /wallet is locked|unlock/i.test(p.err || "");
  const head = p.ok
    ? `<div class="banner ok">${icon("check-circle")}<div class="bn-body"><b>Preview ready</b> — ${esc(fmtZ0(Math.round(parseFloat(p.amount || "0") * ATOM), 6))} to <span class="mono">${esc(shortAddr(p.to, 14, 8))}</span> (fee ${esc(p.fee || "default")}). Nothing has been proven or broadcast yet. Review the output, then <b>Confirm &amp; send</b>.</div></div>`
    : `<div class="banner bad">${icon("alert")}<div class="bn-body"><b>Preview failed</b> — ${esc(p.err || "check the recipient and amount")}${locked ? `<div class="mt8"><button class="btn btn-soft btn-sm" onclick="closeOverlay();openUnlockModal()">${icon("unlock")}Unlock wallet</button></div>` : ""}</div></div>`;
  return `${head}${p.out ? `<pre class="code" style="max-height:180px">${esc(p.out)}</pre>` : ""}`;
}
function renderSendModal() {
  // re-render the send dialog keeping the preview state
  openSend();
}
function showSendPreviewError(msg) {
  S.sendPreview = { ok: false, err: msg };
  const box = $("sendPreviewBox");
  if (box) box.innerHTML = sendPreviewHtml(S.sendPreview);
  refreshSendState();
}
async function previewSend() {
  S.sendPreviewStale = false;
  const snap = sendFormSnapshot();
  if (!snap.to) {
    toast("Recipient is required", "bad");
    showSendPreviewError("Recipient is required.");
    return;
  }
  if (!/^\d+(\.\d{1,8})?$/.test(snap.amount) || parseFloat(snap.amount) <= 0) {
    toast("Amount must be a positive Z0 number (up to 8 decimals)", "bad");
    showSendPreviewError("Amount must be a positive Z0 number (up to 8 decimals).");
    return;
  }
  if (snap.max_inputs && !/^\d+$/.test(snap.max_inputs)) {
    toast("Max inputs must be a whole number", "bad");
    showSendPreviewError("Max inputs must be a whole number between 1 and 8.");
    return;
  }
  const args = { to: snap.to, amount: snap.amount, fee: snap.fee, dry_run: true };
  if (snap.max_inputs) args.max_inputs = snap.max_inputs;
  const box = $("sendPreviewBox");
  const btn = $("sendPrevBtn");
  const go = $("sendGoBtn");
  if (go) go.disabled = true;
  if (box) box.innerHTML = `<div class="loading"><span class="spinner"></span>Building the preview (dry run — nothing proven or broadcast)…</div>`;
  if (btn) btn.disabled = true;
  const j = await quietJob({ cmd: "send", args });
  S.sendPreview = j && j.exit === 0 ? { ok: true, to: snap.to, amount: snap.amount, fee: snap.fee, max_inputs: snap.max_inputs, out: j.out || "" } : { ok: false, to: snap.to, amount: snap.amount, fee: snap.fee, err: (j && (j.err || j.out)) || "Preview failed" };
  // The preview job ran through the dashboard's single-operation slot: refresh the status so a
  // stale `busy_job` captured while the preview was running cannot keep Confirm disabled.
  await refreshWalletIdle(5000);
  if (box) box.innerHTML = sendPreviewHtml(S.sendPreview);
  if (btn) btn.disabled = false;
  refreshSendState();
}
async function confirmSend() {
  if (S.submitGuard) return;
  S.submitGuard = true;
  try {
    const ws = walletState();
    const info = sendConfirmInfo(ws);
    if (info.disabled) {
      toast(info.reason, "bad");
      refreshSendState();
      return;
    }
    const p = S.sendPreview;
    const ok = await confirmDlg({
      title: "Confirm payment",
      icon: "send",
      body: `<div>Send <b>${esc(fmtZ0(Math.round(parseFloat(p.amount) * ATOM), 6))}</b> to:</div><pre class="code" style="max-height:110px">${esc(p.to)}</pre><div>Fee tier: <b>${esc(p.fee)}</b> (the exact total fee including the chain fee floor is shown in the preview). A zero-knowledge proof will be built on this device (minutes on the tablet) and submitted to the network. Payments cannot be reversed.</div>`,
      confirmText: "Confirm & send",
      cancelText: "Back",
    });
    if (!ok) return;
    const args = { to: p.to, amount: p.amount, fee: p.fee, dry_run: false };
    if (p.max_inputs) args.max_inputs = p.max_inputs;
    const j = await runJob({ cmd: "send", args }, { title: "Send payment", icon: "send", hint: "Proving the payment (pa2-prover on CPU; can take many minutes) and submitting it to the node. Progress lines appear below as the official wallet prints them…", action: "send the payment" });
    S.sendPreview = null;
    if (j && j.exit === 0) {
      S.forms["sd.to"] = "";
      S.forms["sd.amount"] = "";
      S.walletErr = null;
    } else if (j) {
      toast("Payment was not submitted — see the failure reason in the operation details", "bad");
    }
    await refreshStatus(false);
    renderView(true);
  } finally {
    S.submitGuard = false;
  }
}
function openTxDetail(i) {
  const tr = (S.extra.transfers && S.extra.transfers.transfers) || [];
  const t = tr[i];
  if (!t) return;
  const m = txMeta(t);
  const isReward = t.type === "in" && (t.kind === "staking" || t.kind === "miner" || t.kind === "mining");
  const mat = rewardMaturity();
  const tip = num(S.extra.transfers && S.extra.transfers.height, num(S.extra.balance && S.extra.balance.height, 0));
  const eb = epochBlocks();
  let matureHtml = "";
  if (isReward && t.height != null && mat) {
    const h = num(t.height);
    const matured = h + mat <= tip;
    const prog = clamp((tip - h) / mat, 0, 1);
    matureHtml = `<div class="mt12">${krow("Maturity", matured ? `<span class="chip ok">mature</span>` : `<span class="chip warn">immature · ${fmtN(Math.max(0, h + mat - tip))} blocks to mature</span>`)}${krow("Matures at block", fmtN(h + mat))}${krow("Reward maturity", fmtN(mat) + " blocks")}</div><div class="prog-wrap mt8"><div class="prog-meta"><span>Maturity progress</span><span>${Math.round(prog * 100)}%</span></div><div class="prog"><i style="width:${prog * 100}%"></i></div></div>`;
  }
  const addr = t.address || "";
  openOverlay(
    `${modalHead(m.title + " · " + m.amountText, m.ic, "Transaction details from the official wallet scan.")}
     <div class="modal-body">
       <div class="rows tight">
         ${krow("Direction", t.type === "in" ? "Incoming" : "Outgoing")}
         ${krow("Kind", esc(String(t.kind || "payment")))}
         ${krow("Amount", `<b class="${m.cls}">${m.sign}${esc(m.amountText)}</b>`)}
         ${krow("Fee", t.type === "out" ? esc(fmtZ0(t.fee || 0, 8)) : "—")}
         ${krow("Block height", t.height != null ? fmtN(t.height) : "pending")}
         ${krow("Estimated time", t.height != null ? fmtEstTime(t.height) : "—")}
         ${krow("Confirmations", fmtN(t.confirmations))}
         ${krow("Status", `<span class="chip ${m.toneS}">${esc(m.statusLabel)}</span>${t.final ? " · finalized" : t.safe ? " · safe (credit depth)" : " · awaiting depth"}`)}
         ${t.epoch != null ? krow("Epoch (derived from height)", esc(String(t.epoch))) : ""}
         ${t.label ? krow("Label", esc(String(t.label))) : ""}
         ${krow("Subaddress index", esc(String(t.subaddress == null ? 0 : t.subaddress)))}
         ${isReward || t.kind === "staking" ? krow("Spent", t.spent ? `<span class="chip neutral">spent</span>` : `<span class="chip ok">unspent</span>`) : ""}
       </div>
       ${matureHtml}
       ${addr ? `<div class="field mt12"><label>${t.type === "in" ? "Receiving" : "Recipient"} address</label><div class="addr-chip"><span class="a">${esc(shortAddr(addr, 16, 10))}</span><button class="icon-mini" title="Copy full address" aria-label="Copy full address" onclick="copyText(this.dataset.v)" data-v="${esc(addr)}">${icon("copy")}</button></div></div>` : ""}
       ${t.commitment ? `<div class="field mt12"><label>Note commitment</label><div class="addr-chip"><span class="a">${esc(shortHash(t.commitment, 18))}</span><button class="icon-mini" title="Copy" aria-label="Copy" onclick="copyText(this.dataset.v)" data-v="${esc(t.commitment)}">${icon("copy")}</button></div></div>` : ""}
       ${t.id ? `<div class="field mt12"><label>Payment id</label><div class="addr-chip"><span class="a">${esc(t.id)}</span><button class="icon-mini" title="Copy" aria-label="Copy" onclick="copyText(this.dataset.v)" data-v="${esc(t.id)}">${icon("copy")}</button></div></div>` : ""}
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Close</button></div>`,
    "wide"
  );
}
/* Address book */
async function openAddressBook() {
  await ensureAddrBook(true);
  renderAddressBookModal();
}
function renderAddressBookModal() {
  const book = S.addrBook || [];
  const rows = book.length
    ? book.map((c, i) => `<div class="lrow"><div class="lr-ic neutral">${icon("user")}</div><div class="lr-main"><div class="lr-t">${esc(c.label)}</div><div class="lr-s mono">${esc(shortAddr(c.address, 18, 10))}</div></div><div class="lr-right"><div class="rowf" style="gap:4px"><button class="icon-mini" title="Copy address" aria-label="Copy address" onclick="copyText(this.dataset.v)" data-v="${esc(c.address)}">${icon("copy")}</button><button class="icon-mini" title="Use in Send" aria-label="Use in Send" onclick="closeOverlay();S.forms['sd.to']=this.dataset.v;openSend()" data-v="${esc(c.address)}">${icon("send")}</button><button class="icon-mini" title="Delete contact" aria-label="Delete contact" onclick="deleteContact(${i})">${icon("trash")}</button></div></div></div>`).join("")
    : `<div class="empty">${icon("book")}<b>No contacts yet</b><span>Add a name and a z0 address to reuse it when sending.</span></div>`;
  openOverlay(
    `${modalHead("Address Book", "book", "Saved names for addresses you pay. Stored only on this device in the dashboard's data folder (public addresses, no keys).")}
     <div class="modal-body">
       <div class="list">${rows}</div>
       <h3 style="font-size:13px;margin:14px 0 8px">Add a contact</h3>
       <div class="frow"><div class="field"><label for="ab.label">Name (1–48 characters)</label><input id="ab.label" class="input" maxlength="48" oninput="S.forms['ab.label']=this.value" value="${esc(S.forms["ab.label"] || "")}" placeholder="e.g. Alice"></div><div class="field"><label for="ab.addr">z0 address</label><input id="ab.addr" class="input mono" oninput="S.forms['ab.addr']=this.value" value="${esc(S.forms["ab.addr"] || "")}" placeholder="z0…"></div></div>
       <div class="note" id="abErr" style="color:var(--red);min-height:18px;margin-top:6px"></div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Close</button><span class="sp"></span><button class="btn btn-primary" onclick="addContact()">${icon("plus")}Add contact</button></div>`,
    "wide"
  );
}
async function saveAddrBook(list) {
  try {
    const r = await postJ("/api/addressbook", { contacts: list });
    S.addrBook = r.contacts || [];
    S.addrBookAt = Date.now();
    return true;
  } catch (e) {
    const err = $("abErr");
    if (err) err.textContent = e.message;
    else toast(e.message, "bad");
    return false;
  }
}
async function addContact() {
  const label = String(S.forms["ab.label"] || "").trim();
  const address = String(S.forms["ab.addr"] || "").trim();
  if (!label || !address) {
    if ($("abErr")) $("abErr").textContent = "Enter both a name and an address.";
    return;
  }
  if (!/^[A-Za-z0-9]+$/.test(address) || !/^z0/i.test(address)) {
    if ($("abErr")) $("abErr").textContent = "That does not look like a z0 address (letters and digits only, starting z0…).";
    return;
  }
  const list = (S.addrBook || []).concat([{ label, address }]);
  if (await saveAddrBook(list)) {
    S.forms["ab.label"] = "";
    S.forms["ab.addr"] = "";
    toast("Contact saved", "ok");
    renderAddressBookModal();
    renderView(false);
  }
}
async function deleteContact(i) {
  const list = (S.addrBook || []).slice();
  const c = list[i];
  if (!c) return;
  const ok = await confirmDlg({ title: "Delete contact", icon: "trash", body: `Remove <b>${esc(c.label)}</b> from the address book?`, confirmText: "Delete", danger: true });
  if (!ok) return;
  list.splice(i, 1);
  if (await saveAddrBook(list)) {
    toast("Contact removed", "ok");
    renderAddressBookModal();
    renderView(false);
  }
}
/* Subaddress */
function newAddressFlow() {
  if (walletState().watchOnly) {
    toast("Subaddresses cannot be created on a watch-only wallet", "bad");
    return;
  }
  openOverlay(`${modalHead("New subaddress", "plus", "A subaddress is a separate address inside the same wallet; funds arrive in the same balance.")}<div class="modal-body"><div class="field"><label for="naLabel">Label (optional)</label><input id="naLabel" class="input" maxlength="48" oninput="S.forms['na.label']=this.value" value="${esc(S.forms["na.label"] || "")}" placeholder="e.g. Rent"></div><div class="note" id="naErr" style="color:var(--red);min-height:18px;margin-top:8px"></div></div><div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><button class="btn btn-primary" onclick="newAddressGo()">${icon("plus")}Create subaddress</button></div>`, "narrow");
}
async function newAddressGo() {
  const label = String(S.forms["na.label"] || "").trim();
  try {
    await walletRpc("new_address", { label });
    S.forms["na.label"] = "";
    closeOverlay();
    toast("Subaddress created", "ok");
    await ensureWallet(true);
    renderView(true);
  } catch (e) {
    if ($("naErr")) $("naErr").textContent = e.message;
  }
}
/* Backup / phrase / view key / recovery */
async function doBackup() {
  const ok = await confirmDlg({ title: "Export backup", icon: "download", body: "The encrypted backup file and its recovery key will be generated, <b>shown once</b>, then deleted from the dashboard. Save both offline and separately. Continue?", confirmText: "Export backup" });
  if (!ok) return;
  await runJob({ cmd: "backup", args: {} }, { title: "Export backup + recovery key", icon: "download", hint: "Encrypting the backup with a fresh recovery key…", action: "export the backup" });
  await refreshStatus(false);
}
async function doShowPhrase() {
  const ok = await confirmDlg({ title: "Show recovery phrase", icon: "key", body: "The 24-word recovery phrase will be shown <b>once</b>. Anyone who sees it can spend this wallet's funds. Make sure nobody is looking. Continue?", confirmText: "Show phrase", danger: true });
  if (!ok) return;
  await runJob({ cmd: "show-phrase", args: {} }, { title: "Recovery phrase", icon: "key", hint: "Decrypting and verifying the phrase…", action: "show the recovery phrase" });
}
async function doExportViewKey(full) {
  const ok = await confirmDlg({ title: "Export view key", icon: "eye", body: "The view key is secret: it reveals this wallet's incoming payments" + (full ? " (with --full also spends and subaddresses)" : "") + ". Store it like a backup. Shown once. Continue?", confirmText: "Export view key", danger: true });
  if (!ok) return;
  await runJob({ cmd: "export-view-key", args: { full: !!full } }, { title: "View key" + (full ? " (full)" : ""), icon: "eye", hint: "Deriving the view key…", action: "export the view key" });
}
function openRecoverModal() {
  const ws = walletState();
  openOverlay(
    `${modalHead("Backup & recovery", "shield", "Recovery is only possible with what you saved offline: the 24-word phrase, or the backup file plus its recovery key.")}
     <div class="modal-body">
       <div class="banner info">${icon("info")}<div class="bn-body"><b>On this device:</b> the encrypted wallet file is <code>data/wallet/z0-wallet.json</code> (Argon2id + AES-256-GCM). It cannot be recovered from the passphrase alone.</div></div>
       <div class="rows tight mt12">
         ${krow("Last backup exported here", ws.wl.last_backup_at ? fmtDay(ws.wl.last_backup_at) : "never on this device")}
         ${krow("Recovery phrase", ws.watchOnly ? "not applicable (watch-only)" : "export with Show recovery phrase")}
         ${krow("Backup file", ws.watchOnly ? "not applicable (watch-only)" : "Export backup + recovery key")}
       </div>
       <div class="rowf mt12"><button class="btn btn-primary" onclick="closeOverlay();doBackup()" ${!ws.unlocked || ws.watchOnly ? "disabled" : ""}>${icon("download")}Export backup</button><button class="btn btn-ghost" onclick="closeOverlay();doShowPhrase()" ${!ws.unlocked || ws.watchOnly ? "disabled" : ""}>${icon("key")}Show recovery phrase</button><button class="btn btn-ghost" onclick="closeOverlay();openTab('staking','bonds')">${icon("layers")}Recover bonds</button></div>
       <div class="note mt12"><b>Restore a wallet</b> (new device or after reinstall): set the wallet mode to full in Settings, then use <b>Import an existing wallet</b> on the wallet page with the 24-word phrase or the backup file + recovery key. After restoring, run <b>Recover bonds</b> in Staking → My Bonds so the local staking keystore is rebuilt from the public bond registry.</div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Close</button></div>`,
    "wide"
  );
}
/* create / restore / watch-only (wallet file absent) */
async function doCreate() {
  const p = S.forms["cw.pass"] || "";
  const p2 = S.forms["cw.pass2"] || "";
  if (p.length < 8) {
    toast("Passphrase must be at least 8 characters", "bad");
    return;
  }
  if (p !== p2) {
    toast("Passphrases do not match", "bad");
    return;
  }
  const ok = await confirmDlg({ title: "Create wallet", icon: "wallet", body: "A new wallet file will be created and a fresh <b>24-word recovery phrase</b> shown once. If you lose both the passphrase and the recovery phrase the funds are gone. Continue?", confirmText: "Create wallet" });
  if (!ok) return;
  const j = await runJob({ cmd: "create", args: { passphrase: p } }, { title: "Create wallet", icon: "wallet", hint: "Generating keys and encrypting the wallet file…", action: "create the wallet", onDone: () => { S.forms["cw.pass"] = ""; S.forms["cw.pass2"] = ""; } });
  if (j && j.exit === 0) {
    clearSealedIfAny();
    toast("Wallet created — save the recovery phrase now", "ok");
    await refreshStatus(true);
  }
}
async function doRestorePhrase() {
  const phrase = String(S.forms["rs.phrase"] || "").trim();
  const pass = S.forms["rs.pass"] || "";
  const birthday = String(S.forms["rs.birthday"] || "0").trim();
  if (phrase.split(/\s+/).length !== 24) {
    toast("The recovery phrase must be 24 words", "bad");
    return;
  }
  if (pass.length < 8) {
    toast("Passphrase must be at least 8 characters", "bad");
    return;
  }
  const ok = await confirmDlg({ title: "Restore wallet", icon: "rotate-ccw", body: "The wallet will be restored from the 24-word phrase and start scanning the chain from the birthday height. Continue?", confirmText: "Restore" });
  if (!ok) return;
  const j = await runJob({ cmd: "restore", args: { phrase, passphrase: pass, birthday } }, { title: "Restore from phrase", icon: "rotate-ccw", hint: "Deriving keys and scanning the chain…", action: "restore the wallet" });
  if (j && j.exit === 0) {
    clearSealedIfAny();
    S.forms["rs.phrase"] = "";
    S.forms["rs.pass"] = "";
    toast("Wallet restored — unlock it now", "ok");
    await refreshStatus(true);
  }
}
async function doRestoreBackup() {
  const backup = String(S.forms["rb.backup"] || "").trim();
  const key = String(S.forms["rb.key"] || "").trim();
  const pass = S.forms["rb.pass"] || "";
  if (!backup || !key) {
    toast("Paste the backup file and the recovery key", "bad");
    return;
  }
  if (pass.length < 8) {
    toast("Passphrase must be at least 8 characters", "bad");
    return;
  }
  const ok = await confirmDlg({ title: "Restore from backup", icon: "rotate-ccw", body: "The wallet will be restored from the backup file and recovery key. Continue?", confirmText: "Restore" });
  if (!ok) return;
  const j = await runJob({ cmd: "restore", args: { backup, recovery_key: key, passphrase: pass, birthday: 0 } }, { title: "Restore from backup", icon: "rotate-ccw", hint: "Decrypting the backup and scanning the chain…", action: "restore the wallet" });
  if (j && j.exit === 0) {
    clearSealedIfAny();
    S.forms["rb.backup"] = "";
    S.forms["rb.key"] = "";
    S.forms["rb.pass"] = "";
    toast("Wallet restored — unlock it now", "ok");
    await refreshStatus(true);
  }
}
async function doCreateWatch() {
  const vk = String(S.forms["vk.text"] || "").trim();
  const p = S.forms["vk.pass"] || "";
  const p2 = S.forms["vk.pass2"] || "";
  if (!vk) {
    toast("Paste the view key", "bad");
    return;
  }
  if (p.length < 8) {
    toast("Passphrase must be at least 8 characters", "bad");
    return;
  }
  if (p !== p2) {
    toast("Passphrases do not match", "bad");
    return;
  }
  const j = await runJob({ cmd: "create-watch", args: { view_key: vk, passphrase: p } }, { title: "Import view key", icon: "eye", hint: "Creating the watch-only wallet file…", action: "create the watch-only wallet" });
  if (j && j.exit === 0) {
    clearSealedIfAny();
    S.forms["vk.text"] = "";
    S.forms["vk.pass"] = "";
    S.forms["vk.pass2"] = "";
    toast("Watch-only wallet created — unlock it now", "ok");
    await refreshStatus(true);
  }
}

/* ------------------------------------------------------------------------------------------------
   14. Control helper & STAKING & VOTING
   ------------------------------------------------------------------------------------------------ */
async function ctl(action, confirmMsg, danger) {
  if (confirmMsg) {
    const ok = await confirmDlg({ title: "Confirm", icon: danger ? "alert" : "info", body: esc(confirmMsg), confirmText: "Confirm", danger: !!danger });
    if (!ok) return;
  }
  try {
    await postJ("/api/control", { action });
    toast("Sent: " + action, "ok");
    setTimeout(() => refreshStatus(false), 900);
  } catch (e) {
    toast(e.message, "bad");
  }
}
function subtabsHtml(tabs, cur, opts) {
  // rc11: Settings opts into a responsive navigation list on phones (`.subtabs.settings-nav`);
  // tablet and desktop keep the existing pill row. Other sub-tab bars are unchanged.
  const cls = opts && opts.nav === "settings" ? "subtabs settings-nav" : "subtabs";
  return `<div class="${cls}" role="tablist">${tabs.map(([id, label, ic, cnt]) => `<button class="subtab ${cur === id ? "on" : ""}" role="tab" aria-selected="${cur === id}" onclick="openSub('${id}')">${ic ? icon(ic, "sm") : ""}${esc(label)}${cnt != null ? `<span class="cnt">${esc(String(cnt))}</span>` : ""}</button>`).join("")}</div>`;
}
function votingInactiveReason() {
  const f = (S.status && S.status.finality) || {};
  const fin = S.node.finality || f;
  const p = (fin && fin.params) || {};
  const mode = fin.mode || f.mode || "none";
  if (mode && mode !== "none") return null;
  let why = "the network stake floor has not been met";
  if (fin.stake_floor_met === false || f.stake_floor_met === false) why = "the network stake floor has not been met yet (not enough Z0 is bonded network-wide)";
  return why;
}
function keyRegistrationNext() {
  const fin = S.node.finality || (S.status && S.status.finality) || {};
  const stake = S.node.stake;
  const height = num(stake && stake.height, num(S.status && S.status.node && S.status.node.height, 0));
  const regs = (fin.registration || []).filter((r) => r && r.deadline_height != null && r.deadline_height >= height);
  regs.sort((a, b) => a.deadline_height - b.deadline_height);
  const next = regs[0] || null;
  if (!next) return null;
  return { period: next.period, deadline: next.deadline_height, first: next.first_height, inBlocks: Math.max(0, next.deadline_height - height), registered: next.registered };
}
function votingReadinessItems() {
  const s = S.status || {};
  const v = s.voter || {};
  const f = S.node.finality || s.finality || {};
  const wl = walletState().wl;
  const nextReg = keyRegistrationNext();
  const offences = Array.isArray(f.offences) ? f.offences.length : Array.isArray(s.finality && s.finality.offences) ? s.finality.offences.length : 0;
  const items = [];
  items.push({ label: "Voter process", value: v.running ? "Running" + (v.pid ? " · pid " + v.pid : "") : "Not running", ok: !!v.running, warn: !v.running });
  items.push({ label: "Voting key", value: v.key_exists ? "Present" : "Missing", ok: !!v.key_exists, warn: !v.key_exists });
  items.push({ label: "Voting journal", value: v.initialized ? "Present" : "Not initialised", ok: !!v.initialized, warn: !v.initialized });
  if (walletState().mode === "full") items.push({ label: "Wallet pairing", value: wl.has_voter_pairing ? "Paired" : "Not paired", ok: !!wl.has_voter_pairing, warn: !wl.has_voter_pairing });
  items.push({ label: "Period keys (network)", value: (f.period_keys != null ? f.period_keys : "—") + " registered", ok: true });
  items.push({ label: "Next key registration", value: nextReg ? "Period " + nextReg.period + " · in " + fmtN(nextReg.inBlocks) + " blocks" : "—", ok: true });
  items.push({ label: "Offences", value: String(offences), ok: offences === 0, warn: offences > 0, bad: offences > 0 });
  items.push({ label: "Network finality", value: f.mode && f.mode !== "none" ? "Active · " + f.mode : "Inactive (stake floor not met)", ok: !!(f.mode && f.mode !== "none"), neutral: !(f.mode && f.mode !== "none") });
  items.push({ label: "Votes reported (local)", value: fmtN(v.votes_reported || 0) + " line(s)", ok: true });
  return items;
}
function votingReadinessHtml() {
  return `<div class="checklist">${votingReadinessItems()
    .map((i) => `<div class="check-item"><div class="ci-ic ${i.bad ? "bad" : i.warn ? "warn" : i.neutral ? "neutral" : ""}">${icon(i.neutral ? "clock" : i.warn || i.bad ? "alert" : "check")}</div><span class="ci-l">${esc(i.label)}</span><span class="ci-v ${i.bad ? "bad" : i.warn ? "warn" : ""}">${esc(i.value)}</span></div>`)
    .join("")}</div>`;
}
function votingExplanationBanner() {
  const s = S.status || {};
  const v = s.voter || {};
  const ws = walletState();
  const f = S.node.finality || s.finality || {};
  const reasons = [];
  if (!v.running) reasons.push("The voter process is not running — restart the node & voter from the Voting tab or System → Services.");
  const why = votingInactiveReason();
  if (why) reasons.push("Network finality is not active because " + why + ". Blocks settle by credit depth until then; your voter is running and eligible and will vote automatically once finality activates.");
  if (ws.mode === "full" && ws.exists && !ws.wl.has_voter_pairing) reasons.push("The wallet is not paired with this tablet's voter yet — pair it on the Voting tab so the staking daemon can register weekly keys.");
  if (ws.mode === "voting-only") reasons.push("Wallet mode is voting-only: the node's voter runs with its own key; no wallet is paired on this device.");
  if (!reasons.length) return `<div class="banner ok">${icon("check-circle")}<div class="bn-body"><b>Voting is running:</b> finality is active and the voter is casting votes for registered keys. Voting pays no separate reward.</div></div>`;
  return `<div class="banner info">${icon("info")}<div class="bn-body"><b>Why voting may not be occurring yet:</b> ${esc(reasons.join(" "))}</div></div>`;
}
function viewStaking() {
  const sub = S.sub.staking || "overview";
  const bonds = S.bonds;
  const tabs = [["overview", "Overview", "layers"], ["bonds", "My Bonds", "box", bonds ? bonds.count : null], ["voting", "Voting", "users"], ["network", "Network", "cloud"], ["advanced", "Advanced", "terminal"]];
  let body = "";
  if (sub === "bonds") body = stakingBonds();
  else if (sub === "voting") body = stakingVoting();
  else if (sub === "network") body = stakingNetwork();
  else if (sub === "advanced") body = stakingAdvanced();
  else body = stakingOverview();
  return pageHead("Staking & Voting", "Manage your bonds, staking daemon and finality voting.", "") + subtabsHtml(tabs, sub) + body;
}
function daemonChip() {
  const ws = walletState();
  if (vjRecoverable("wallet")) return `<span class="chip bad">${icon("alert")}Stopped — voting history belongs to another device</span>`;
  if (ws.daemonPaused) return `<span class="chip warn">${icon("layers")}Paused — wallet operation in progress</span>`;
  if (ws.starting) return `<span class="chip warn"><span class="spinner" style="width:11px;height:11px"></span>Starting…</span>`;
  if (ws.staking) return `<span class="chip ok">${icon("check")}Running${ws.wl.daemon_uptime_secs != null ? " · " + fmtDur(ws.wl.daemon_uptime_secs) : ""}</span>`;
  return `<span class="chip neutral">Stopped</span>`;
}
function stakingOverview() {
  const s = S.status || {};
  const n = s.node || {};
  const ws = walletState();
  const stake = S.node.stake;
  const bonds = S.bonds;
  const rd = rewardsData();
  const h = holdings();
  const activeCount = bonds ? bonds.list.filter((b) => b.status === "active").length : null;
  const pendingCount = bonds ? bonds.list.filter((b) => b.status === "pending" || b.status === "submitted").length : null;
  const unbondCount = bonds ? bonds.list.filter((b) => b.status === "unbonding").length : null;
  const epoch = stake && stake.epoch != null ? stake.epoch : n.epoch;
  const eb = num(stake && stake.epoch_blocks) || 2880;
  const aw = stake && stake.attestation_window ? stake.attestation_window : null;
  const nextReg = keyRegistrationNext();
  const recorded = rd.recorded != null ? rd.recorded : h.recorded;
  // v3.2.0: guided recovery banners and the compact recovery/signing status block come first,
  // from the typed status only (wallet screen shows the wallet journal, this screen the voter's
  // as well as the wallet's on the Overview where the staking daemon lives).
  let html = vjBannerBlock("wallet") + vjBannerBlock("voter");
  if (vjActive("wallet") || vjActive("voter")) html += `<div class="mb12">${vjStatusBlockHtml(vjActive("wallet") ? "wallet" : "voter")}</div>`;
  if (!stake) html += `<div class="banner info mb12"><span class="spinner"></span><div class="bn-body">Loading staking information from the node…</div></div>`;

  // stats row
  const estNote = bonds && bonds.list.length && bonds.list[0].est ? `~${fmtZ0(bonds.list[0].est, 6)} / epoch per 100 Z0 · CLI estimate` : "per-bond estimate shown on the bond cards";
  html += `<div class="stats">
    ${statCard({ icon: "layers", k: "Active Stake", v: bonds ? fmtZ0(bonds.active, 2) : "—", s: bonds ? `${activeCount} bond${activeCount === 1 ? "" : "s"} · epoch ${epoch != null ? epoch : "—"} active` : "unlock to load bonds", tone: "" })}
    ${statCard({ icon: "clock", k: "Pending Activation", v: bonds ? fmtZ0(bonds.pending, 2) : "—", s: bonds ? `${pendingCount} bond${pendingCount === 1 ? "" : "s"} · activates in ${pendingCount ? Math.max(1, (bonds.list.find((b) => b.status === "pending") || {}).activation != null ? bonds.list.find((b) => b.status === "pending").activation - epoch : 1) : 0} epoch(s)` : "—", tone: "amber" })}
    ${statCard({ icon: "rotate-ccw", k: "Unbonding", v: bonds ? fmtZ0(bonds.unbonding, 2) : "—", s: bonds ? `${unbondCount} bond${unbondCount === 1 ? "" : "s"} in the exit wait` : "—", tone: "violet" })}
    ${statCard({ icon: "gift", k: "Recorded Rewards", v: recorded != null ? fmtZ0(recorded, 6) : "—", s: rd.recordedNoteCount != null ? `${rd.recordedNoteCount} attestation note${rd.recordedNoteCount === 1 ? "" : "s"}` : "staking rewards recorded", tone: "blue" })}
  </div>`;

  // v3.2.0: automatic staking card (state, approval banner, pending proposal, history) and the
  // spending lock text. Additive: the existing staking content below is unchanged.
  html += autoStakeCardHtml();

  // finality banner
  html += `<div class="mt12">${votingExplanationBanner()}</div>`;

  // epoch + daemon row
  const winSpan = aw ? Math.max(1, aw.last_height - aw.first_height + 1) : null;
  const winDone = aw && stake && stake.height != null ? clamp(num(stake.height) - aw.first_height + 1, 0, winSpan) : null;
  const nextAct = bonds ? bonds.list.filter((b) => b.status === "pending").map((b) => b.activation).filter((x) => x != null).sort((a, b) => a - b)[0] : null;
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("calendar")}</div><h2>Epoch &amp; Attestation Window</h2><span class="sp"></span>${stake ? `<span class="chip neutral">${fmtN(eb)} blocks / epoch</span>` : ""}</div>
      <div class="grid g2" style="gap:12px">
        <div><div class="hb-k">Current epoch</div><div style="font-size:26px;font-weight:750;letter-spacing:-.02em">${epoch != null ? esc(String(epoch)) : "—"}</div><div class="note">${aw ? "Attestation window " + fmtN(aw.first_height) + " – " + fmtN(aw.last_height) : "window not reported"}</div></div>
        <div><div class="hb-k">Next activation</div><div style="font-size:20px;font-weight:700">${nextAct != null ? "Epoch " + esc(String(nextAct)) : bonds ? "None pending" : "—"}</div><div class="note">${nextAct != null && epoch != null ? (nextAct - epoch) + " epoch(s) away" : bonds ? "all bonds active or exiting" : "unlock to refresh bonds"}</div></div>
      </div>
      ${aw && winSpan ? `<div class="prog-wrap mt12"><div class="prog-meta"><span>Window progress</span><span>${fmtN(winDone)} / ${fmtN(winSpan)} blocks (${Math.round((winDone / winSpan) * 100)}%)</span></div><div class="prog"><i style="width:${(winDone / winSpan) * 100}%"></i></div><div class="note">Attestations for epoch ${esc(String(aw.epoch))} can be included between blocks ${fmtN(aw.first_height)} and ${fmtN(aw.last_height)}. The daemon submits at a random point in the first half of the window.</div></div>` : ""}
      <div class="rows tight mt12">
        ${krow("Key registration", nextReg ? `Period ${esc(String(nextReg.period))} · ${nextReg.registered != null ? nextReg.registered + " registered · " : ""}deadline block ${fmtN(nextReg.deadline)} (in ${fmtN(nextReg.inBlocks)} blocks)` : "no open registration period")}
        ${krow("Reward maturity", rewardMaturity() != null ? fmtN(rewardMaturity()) + " blocks" : "—")}
        ${krow("Eligible weight (network)", stake && stake.eligible_weight != null ? fmtZ0(stake.eligible_weight, 2) : "—")}
      </div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic">${icon("layers")}</div><h2>Staking Daemon</h2><span class="sp"></span>${daemonChip()}</div>
      <div class="rows tight">
        ${krow("Status", vjRecoverable("wallet") ? `<span class="bad">Stopped — voting history belongs to another device</span> <button type="button" class="link-btn" onclick="vjOpenReview('wallet')">${esc(VJ_COPY.review)}</button>` : ws.daemonPaused ? `<span class="warn">Paused — wallet operation in progress</span> <span class="note">(resumes automatically)</span>` : ws.starting ? `<span class="warn">Starting…</span>` : ws.staking ? `<span class="ok">Running</span> · ${fmtDur(ws.wl.daemon_uptime_secs)}` : `<span class="mut">Stopped</span>`)}
        ${krow("Mode", ws.stakingLocked ? `<span class="chip blue">${icon("lock")}Restricted signing · spending locked</span>` : ws.staking ? `<span class="chip ok">restricted signing</span>` : "—")}
        ${krow("Wallet", ws.unlocked ? `<span class="ok">unlocked for spending</span>` : ws.staking ? "locked for spending" : "locked")}
      </div>
      <div class="note mt8">The official <code>z0-wallet staking-daemon</code> attests and claims for every active bond in each epoch window and registers weekly/per-period voting keys. It runs with restricted signing: only the staking keystore key stays in memory (<b>attest, not spend</b>); the dashboard locks spending and wipes the passphrase when it starts.</div>
      <div class="rowf mt12">
        <button class="btn btn-primary" onclick="startDaemonFlow()" ${ws.staking || ws.starting || ws.mode !== "full" || ws.busy || ws.restorePending ? "disabled" : ""}>${icon("play")}Start automatic attestations</button>
        <button class="btn btn-ghost" onclick="stopDaemonFlow()" ${!ws.staking ? "disabled" : ""}>${icon("square")}Stop daemon</button>
      </div>
      ${ws.restorePending ? `<div class="note mt8"><b>Restored from backup — signing locked:</b> confirm the previous device is retired in Settings → Backup & recovery before starting automatic attestations.</div>` : ws.mode !== "full" ? `<div class="note mt8">Automatic attestations need wallet mode <b>full</b>.</div>` : !ws.unlocked && !ws.staking ? `<div class="note mt8">Unlock the wallet first (spending session); starting the daemon then locks spending again.</div>` : ""}
    </div>
  </div>`;

  // bonds preview + voting readiness
  const preview = bonds ? bonds.list.slice(0, 4) : [];
  const cc = chartColors();
  // WP3 F021: the composition donut counts every state truthfully — Unbonding is only the exit
  // wait (exiting / unlocking); exitable and exited bonds have their own slice and are never
  // counted as "Unbonding". Rows with a zero amount are hidden except the three base slices.
  const compSegs = bonds
    ? [
        { label: "Active", value: bonds.active, color: cc.em },
        { label: "Pending activation", value: bonds.pending, color: cc.amber },
        { label: "Unbonding (exit wait)", value: bonds.unbonding, color: cc.violet },
        { label: "Exitable — ready to withdraw", value: bonds.exitable || 0, color: cc.blue },
        { label: "Exited", value: bonds.exited || 0, color: cc.mut },
        { label: "Unbond request submitted", value: bonds.unstakeRequested || 0, color: cc.amber },
        { label: "Ejected", value: bonds.ejected || 0, color: cc.red },
        { label: "Slashed", value: bonds.slashed || 0, color: cc.red },
      ].filter((s, i) => i < 3 || (s.value || 0) > 0)
    : [];
  const compHtml = bonds
    ? `<div class="donut-wrap mb12">${donutSvg(compSegs, fmtAmt(bonds.total || 0, 0), "bonded Z0")}<div class="donut-legend">${compSegs.map((s) => `<div class="dl"><span><i style="background:${s.color}"></i>${esc(s.label)}</span><b class="tnum">${esc(fmtZ0(s.value || 0, 2))}</b></div>`).join("")}<div class="dl"><span class="mut">Total bonded</span><b class="tnum">${esc(fmtZ0(bonds.total, 2))}</b></div></div></div>`
    : "";
  const bondRows = preview.length
    ? `<div class="list">${preview.map((b) => bondRow(b)).join("")}</div>`
    : bonds
    ? `<div class="empty">${icon("box")}<b>No bonds yet</b><span>Stake Z0 to create open-ended bonds. Minimum 100 Z0 per bond, at most 16 bonds.</span></div>`
    : `<div class="empty">${icon(ws.unlocked ? "box" : "lock")}<b>${ws.unlocked ? "Loading bonds…" : "Bonds are locked"}</b><span>${ws.unlocked ? "Reading the bond list from the official wallet…" : "Unlock the wallet to load your bond list."}</span></div>`;
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("box")}</div><h2>Your Bonds ${bonds ? `<span class="card-sub">${bonds.count} total · ${fmtZ0(bonds.total, 2)}</span>` : ""}</h2><span class="sp"></span><button class="link-btn" onclick="openSub('bonds')">View all bonds ${icon("chev-right", "sm")}</button></div>
      ${compHtml}${bondRows}
      <div class="rowf mt12"><button class="btn btn-primary" onclick="openStakeModal()" ${ws.watchOnly ? "disabled title=\"Watch-only wallets cannot stake\"" : (!ws.unlocked ? "title=\"Unlock the wallet to stake\"" : "")}>${icon("plus")}Stake Z0</button><button class="btn btn-ghost" onclick="openManageBonds()" ${ws.watchOnly ? "disabled title=\"Watch-only wallets cannot stake\"" : (!ws.unlocked ? "title=\"Unlock the wallet to stake\"" : "")}>${icon("sliders")}Manage bonds</button><button class="btn btn-ghost" onclick="ensureBonds(true)" ${S.bondsLoading ? "disabled" : ""}>${icon("refresh")}Refresh</button></div>
      <div class="note mt8">${esc(estNote)}. Estimates are computed by the official CLI from current network parameters — not a promise.</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic violet">${icon("users")}</div><h2>Voting Readiness</h2></div>
      ${votingReadinessHtml()}
      <div class="rowf mt12"><button class="btn btn-blue" onclick="openSub('voting')">${icon("users")}Voting details</button><button class="btn btn-ghost" onclick="ctl('restart','Restart the node? The voter is restarted with it and keeps its key and journal.')">${icon("refresh")}Restart voter</button></div>
    </div>
  </div>`;

  // advanced details accordion
  html += `<details class="card mt16" data-det="adv-details"${S.openDet["adv-details"] ? " open" : ""} ontoggle="detToggle('adv-details',this.open);if(this.open)loadDaemonLog()"><summary style="cursor:pointer;display:flex;align-items:center;gap:9px;font-weight:650;list-style:none">${icon("terminal")}Advanced Details (Logs &amp; Diagnostics)<span class="sp" style="flex:1"></span><span class="note">daemon log · raw staking data</span></summary><div class="mt12" id="dlog"><div class="loading"><span class="spinner"></span>Loading the staking daemon log…</div></div><div class="note mt8">Raw node data and full logs are in the <button class="link-btn" onclick="openSub('advanced')">Advanced</button> tab.</div></details>`;
  return html;
}
function bondRow(b) {
  const ws = walletState();
  const st = b.status;
  const meta = bondMeta(b);
  // WP3 F021: Unbond is offered for active / pending / submitted bonds AND ejected bonds (the
  // CLI's "ejected (unstake to get the coins back)"); never for an unbond request already
  // submitted (unstake_requested / unbonding) or for exitable / exited / slashed bonds.
  const canUnbond = (st === "active" || st === "pending" || st === "submitted" || st === "ejected") && ws.unlocked && !ws.watchOnly && !ws.busy;
  return `<div class="lrow">
    <div class="lr-ic ${meta.lr}">${icon("box")}</div>
    <div class="lr-main"><div class="lr-t">Bond #${esc(String(b.index))} <span class="mut" style="font-weight:500">· ${esc(fmtZ0(b.denom, 2))}</span></div><div class="lr-s">Activation epoch ${esc(String(b.activation == null ? "—" : b.activation))} · rewards ${esc(fmtZ0(b.claimed, 6))}${b.claims ? ` (${b.claims} claim${b.claims === 1 ? "" : "s"})` : ""} · missed ${esc(String(b.missed))}${b.est ? " · est ~" + esc(fmtZ0(b.est, 6)) + "/epoch" : ""}</div></div>
    <div class="lr-right"><span class="chip ${meta.tone}">${esc(meta.label)}</span>${canUnbond ? `<button class="btn btn-ghost btn-sm" onclick="unbondBond(${b.index})">Unbond</button>` : `<span class="tiny mut">${esc(bondStatusTail(st))}</span>`}</div>
  </div>`;
}
function stakingBonds() {
  const ws = walletState();
  const bonds = S.bonds;
  const h = holdings();
  const rd = rewardsData();
  let html = "";
  if (ws.mode !== "full") {
    return `<div class="card"><div class="empty">${icon("layers")}<b>Staking needs wallet mode full</b><span>Current mode: ${esc(ws.mode)}. Bonds belong to the signing wallet; in watch-only or voting-only mode you can still see the node's staking network data on the Network tab.</span><button class="btn btn-primary" onclick="openTab('settings','wallet')">Wallet settings</button></div></div>`;
  }
  if (!ws.exists) return `<div class="card"><div class="empty">${icon("wallet")}<b>No wallet yet</b><span>Create or import a wallet first.</span><button class="btn btn-primary" onclick="openTab('wallet')">Open wallet</button></div></div>`;
  if (!ws.unlocked) {
    html += `<div class="banner ${ws.stakingLocked ? "ok" : "info"} mb12">${icon(ws.stakingLocked ? "layers" : "lock")}<div class="bn-body">${ws.stakingLocked ? "<b>Automatic attestations are running; spending is locked.</b> Bonds below come from the last synced list. Unlock the spending session to stake, unbond, withdraw or refresh bonds." : "<b>The wallet is locked.</b> Unlock the spending session to stake, unbond, withdraw or refresh bonds."} <button class="link-btn" onclick="openUnlockModal()">Unlock wallet</button></div></div>`;
  }
  const active = bonds ? bonds.list.filter((b) => b.status === "active") : [];
  const pending = bonds ? bonds.list.filter((b) => b.status === "pending" || b.status === "submitted") : [];
  const unbonding = bonds ? bonds.list.filter((b) => b.status === "unbonding") : [];
  // WP3 F021: exitable and exited bonds are counted apart from Unbonding (exit wait).
  const exitable = bonds ? bonds.list.filter((b) => b.status === "exitable") : [];
  const exited = bonds ? bonds.list.filter((b) => b.status === "exited") : [];
  const other = bonds ? bonds.list.filter((b) => !["active", "pending", "submitted", "unbonding", "exitable", "exited"].includes(b.status)) : [];
  html += `<div class="stats">
    ${statCard({ icon: "layers", k: "Active", v: bonds ? fmtZ0(bonds.active, 2) : "—", s: active.length + " bond(s)", tone: "" })}
    ${statCard({ icon: "clock", k: "Pending activation", v: bonds ? fmtZ0(bonds.pending, 2) : "—", s: pending.length + " bond(s)", tone: "amber" })}
    ${statCard({ icon: "rotate-ccw", k: "Unbonding", v: bonds ? fmtZ0(bonds.unbonding, 2) : "—", s: unbonding.length + " bond(s) · exit wait", tone: "violet" })}
    ${statCard({ icon: "rotate-ccw", k: "Exitable / Exited", v: bonds ? fmtZ0((bonds.exitable || 0) + (bonds.exited || 0), 2) : "—", s: bonds ? exitable.length + " ready to withdraw · " + exited.length + " exited" : "—", tone: "blue" })}
    ${statCard({ icon: "gift", k: "Rewards earned", v: bonds ? fmtZ0(bonds.claimed, 6) : "—", s: bonds ? bonds.claims + " claim(s) · " + bonds.missed + " missed" : "—", tone: "blue" })}
  </div>`;
  html += `<div class="rowf mt16"><button class="btn btn-primary" onclick="openStakeModal()" ${ws.watchOnly ? "disabled title=\"Watch-only wallets cannot stake\"" : (!ws.unlocked ? "title=\"Unlock the wallet to stake\"" : "")}>${icon("plus")}Stake Z0</button><button class="btn btn-ghost" onclick="openManageBonds()" ${ws.watchOnly ? "disabled title=\"Watch-only wallets cannot stake\"" : (!ws.unlocked ? "title=\"Unlock the wallet to stake\"" : "")}>${icon("sliders")}Unstake / withdraw / recover…</button><button class="btn btn-ghost" onclick="ensureBonds(true)" ${S.bondsLoading ? "disabled" : ""}>${icon("refresh")}Refresh bonds${S.bondsLoading ? " …" : ""}</button><span class="sp"></span>${bonds ? `<span class="note">${bonds.header ? "height " + fmtN(bonds.header.height) + " · epoch " + bonds.header.epoch + " · eligible " + fmtZ0(bonds.header.eligible, 2) : ""}${S.bondsAt ? " · updated " + fmtAgo(S.bondsAt) : ""}</span>` : ""}</div>`;
  if (S.bondsErr) html += `<div class="banner bad mt12">${icon("alert")}<div class="bn-body">${esc(S.bondsErr)}</div></div>`;
  // An unfinished stake (the wallet's persisted stake queue) is shown even when there are no
  // bonds yet: the CLI refuses a new stake until the queued bonds are created.
  if (bonds && bonds.queueCount) html += `<div class="banner warn mt12">${icon("alert")}<div class="bn-body"><b>Unfinished stake:</b> ${esc(bonds.queueLine)} — a new stake is refused until these are created. Open <b>Stake Z0</b> and choose <b>Resume pending stake</b>.</div></div>`;
  if (!bonds) {
    html += `<div class="card mt12">${S.bondsLoading ? `<div class="loading"><span class="spinner"></span>Loading bonds from the official wallet…</div>` : `<div class="empty">${icon("box")}<b>No bond data yet</b><span>${ws.unlocked ? "Refresh to load your bonds, or create your first bond with Stake Z0." : "Unlock the wallet to load your bonds."}</span></div>`}</div>`;
  } else if (!bonds.count) {
    html += `<div class="card mt12"><div class="empty">${icon("box")}<b>No bonds yet</b><span>Open-ended bonds need at least 100 Z0 each; a bond starts earning from the epoch after it is created.</span><button class="btn btn-primary" onclick="openStakeModal()" ${ws.watchOnly ? "disabled title=\"Watch-only wallets cannot stake\"" : (!ws.unlocked ? "title=\"Unlock the wallet to stake\"" : "")}>${icon("plus")}Stake Z0</button></div></div>`;
  } else {
    const card = (b) => {
      const st = b.status;
      const meta = bondMeta(b);
      // WP3 F021: the same status table as bondRow (exitable / exited say "withdraw below",
      // an unmined unbond request has no Unbond button, ejected is not Slashed and can be
      // unstaked from here).
      const bondCls = st === "pending" || st === "submitted" || st === "unstake_requested" ? "pending" : st === "unbonding" || st === "exitable" ? "unbonding" : st === "slashed" || st === "ejected" ? "slashed" : st === "exited" ? "exited" : "";
      const canUnbond = (st === "active" || st === "pending" || st === "submitted" || st === "ejected") && ws.unlocked && !ws.watchOnly && !ws.busy;
      return `<div class="bond ${bondCls}" data-bond-status="${esc(st)}" title="${esc(b.raw)}">
        <div class="bond-h"><div class="card-ic ${meta.lr}">${icon("box")}</div><div class="bid">Bond #${esc(String(b.index))}</div><span class="chip ${meta.tone}">${esc(meta.label)}</span><div class="bamt">${esc(fmtZ0(b.denom, 2))}</div></div>
        <div class="bond-meta">
          <div><div class="bm-k">Activation epoch</div><div class="bm-v">${esc(String(b.activation == null ? "—" : b.activation))}${b.term ? ` · term ${esc(String(b.term))} epochs` : " · open-ended"}</div></div>
          <div><div class="bm-k">Status detail</div><div class="bm-v">${esc(b.state || "—")}</div></div>
          <div><div class="bm-k">Rewards earned</div><div class="bm-v ok">${esc(fmtZ0(b.claimed, 6))} <span class="mut" style="font-weight:400">· ${b.claims} claim${b.claims === 1 ? "" : "s"}</span></div></div>
          <div><div class="bm-k">Missed epochs</div><div class="bm-v ${b.missed ? "warn" : ""}">${esc(String(b.missed))}</div></div>
          <div><div class="bm-k">Estimated reward</div><div class="bm-v">${b.est != null ? "~" + esc(fmtZ0(b.est, 6)) + " / epoch" : "—"}</div></div>
          <div><div class="bm-k">Bond index</div><div class="bm-v">#${esc(String(b.index))}</div></div>
        </div>
        <div class="bond-f"><span class="note" style="flex:1">${b.est != null ? "Estimate from current network parameters (CLI), not a promise." : ""}</span>${canUnbond ? `<button class="btn btn-ghost btn-sm" onclick="unbondBond(${b.index})">${icon("minus")}Unbond</button>` : `<span class="tiny mut">${st === "unbonding" ? "exit wait in progress" : esc(bondStatusTail(st))}</span>`}</div>
      </div>`;
    };
    html += `<div class="mt16"><div class="card-h"><h2 style="font-size:14px">${esc("All bonds")}</h2><span class="card-sub">${bonds.count} bond(s) · ${esc(fmtZ0(bonds.total, 2))} bonded</span></div><div class="bonds">${bonds.list.map(card).join("")}</div></div>`;
  }
  html += `<div class="banner warn mt16">${icon("alert")}<div class="bn-body"><b>Bond rules (mainnet):</b> minimum 100 Z0 per bond · at most 16 bonds per stake · activation one epoch after creation · open-ended bonds stay until you unbond · unbonding exits 7 epochs after the request epoch (E+8) and cannot be cancelled · an offline epoch earns no reward (no slashing for being offline) · never run the same staking keys on two machines.</div></div>`;
  return html;
}
function stakingVoting() {
  const s = S.status || {};
  const n = s.node || {};
  const v = s.voter || {};
  const wl = walletState().wl;
  const ws = walletState();
  const fin = S.node.finality || s.finality || {};
  const params = fin.params || {};
  const fm = fin.mode || s.finality && s.finality.mode || "none";
  const offenses = Array.isArray(fin.offences) ? fin.offences : Array.isArray(s.finality && s.finality.offences) ? s.finality.offences : [];
  const canPair = ws.mode === "full" && ws.exists && ws.unlocked && !ws.busy && !ws.starting;
  // v3.2.0: guided voter banner from the typed status only, above any diagnostic text.
  let html = vjBannerBlock("voter");
  if (vjActive("voter") || vjActive("wallet")) html += `<div class="mb12">${vjStatusBlockHtml(vjActive("voter") ? "voter" : "wallet")}</div>`;
  html += votingExplanationBanner();
  html += `<div class="split mt12">
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("users")}</div><h2>Voter Process</h2><span class="sp"></span>${v.running ? `<span class="chip ok">${icon("check")}Running · pid ${esc(String(v.pid || ""))}</span>` : `<span class="chip bad">${icon("x")}Not running</span>`}</div>
      <div class="rows tight">
        ${krow("Uptime", fmtDur(v.uptime_secs))}
        ${krow("Voter identity", v.key_exists ? `<span class="ok">present</span> · existing identity preserved` : `<span class="warn">not created</span>`)}
        ${krow("Vote journal", vjRecoverable("voter") ? `<span class="bad">blocked — written on another device</span>` : v.initialized ? `<span class="ok">present</span> · journal lock held by the voter` : `<span class="warn">not initialised</span>`)}
        ${krow("Votes reported (local log)", fmtN(v.votes_reported || 0) + " line(s)")}
        ${krow("Last vote line", v.last_vote_line ? `<span class="mono tiny">${esc(String(v.last_vote_line))}</span>` : "—")}
        ${krow("Wait for node", v.waiting_for_node ? `<span class="warn">waiting</span>` : "no")}
      </div>
      <div class="rowf mt12"><button class="btn btn-primary" onclick="ctl('start')" ${n.running ? "disabled" : ""} title="${n.running ? "The node is already running" : ""}">${icon("play")}Start node &amp; voter</button><button class="btn btn-ghost" onclick="ctl('restart','Restart the node? The voter is restarted with it and keeps its key and journal.')">${icon("refresh")}Restart voter</button><button class="btn btn-danger" onclick="ctl('stop','Stop the node? The voter exits with it; the journal and key are kept.', true)">${icon("square")}Stop node &amp; voter</button></div>
      <div class="note mt8">The voter runs as a child of z0d (z0d re-spawns it if it exits). Its key and journal (<code>data/voter/voter.key</code>, <code>votes</code>) are preserved across restarts and updates; a second voter on the same journal is refused by the journal lock.</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic violet">${icon("shield")}</div><h2>Finality</h2><span class="sp"></span><span class="chip ${fm !== "none" ? "ok" : "warn"}">${fm !== "none" ? "Active · " + esc(fm) : "Inactive (none)"}</span></div>
      <div class="rows tight">
        ${krow("Enabled / active", (fin.enabled != null ? String(fin.enabled) : (s.finality && s.finality.enabled != null ? String(s.finality.enabled) : "—")) + " / " + (fin.active != null ? String(fin.active) : s.finality && s.finality.active != null ? String(s.finality.active) : "—"))}
        ${krow("Justified height", fmtN(fin.justified_height != null ? fin.justified_height : s.finality && s.finality.justified_height))}
        ${krow("Finalized height", fmtN(fin.finalized_height != null ? fin.finalized_height : s.finality && s.finality.finalized_height))}
        ${krow("Stake floor met", fin.stake_floor_met === true || (s.finality && s.finality.stake_floor_met === true) ? `<span class="ok">yes</span>` : `<span class="warn">no</span>`)}
        ${krow("Period keys (network)", fmtN(fin.period_keys != null ? fin.period_keys : s.finality && s.finality.period_keys) + " registered")}
        ${krow("Vote pool", fmtN(fin.vote_pool != null ? fin.vote_pool : s.finality && s.finality.vote_pool))}
        ${krow("Offences", String(offenses.length), offenses.length ? "bad" : "ok")}
        ${krow("Finality lag / depth", fmtN(fin.finality_lag) + " / " + fmtN(fin.finality_depth))}
        ${krow("Parameters", params.activation_height != null ? `activation ${fmtN(params.activation_height)} · key period ${fmtN(params.key_period_blocks)} blocks · vote window ${fmtN(params.vote_window)} · quorum ${fmtN(params.quorum_numerator)}/${fmtN(params.quorum_denominator)} · min stake ${esc(String(params.min_stake_share != null ? params.min_stake_share : "—"))} · ${fmtN(params.min_stake_bonds)} bonds · weekly from ${fmtN(params.weekly_from)}` : "—")}
      </div>
      <div class="note mt8">Finality turns active when the network's stake floor is met (enough Z0 bonded in enough bonds). Until then blocks settle by credit depth. The node exposes no per-vote accept/reject RPC — what you see is the local voter report plus on-chain finality state, links, key registrations and offences.</div>
    </div>
  </div>`;

  // Key registration schedule
  const regs = fin.registration || [];
  const weeklyReg = fin.weekly && fin.weekly.registration;
  let regHtml = "";
  if (regs.length) {
    regHtml += `<h3 style="font-size:13px;margin:0 0 6px">Period key registration (session keys per 360-block period)</h3><div class="table-wrap"><table class="tbl"><thead><tr><th>Period</th><th>Opens</th><th>Deadline</th><th class="num">Registered (network)</th></tr></thead><tbody>${regs.map((r) => `<tr><td>${esc(String(r.period))}</td><td>${fmtN(r.first_height)}</td><td>${fmtN(r.deadline_height)}</td><td class="num">${fmtN(r.registered)}</td></tr>`).join("")}</tbody></table></div>`;
  }
  if (weeklyReg && typeof weeklyReg === "object") {
    regHtml += `<h3 style="font-size:13px;margin:14px 0 6px">Weekly key registration</h3><div class="table-wrap"><table class="tbl"><thead><tr><th>Week</th><th>Context epoch</th><th>Opens</th><th>Closes</th><th>First period</th><th class="num">Registered (network)</th></tr></thead><tbody><tr><td>${esc(String(weeklyReg.week))}</td><td>${esc(String(weeklyReg.epoch))}</td><td>${fmtN(weeklyReg.first_height)}</td><td>${fmtN(weeklyReg.last_height)}</td><td>${fmtN(weeklyReg.first_period)}</td><td class="num">${fmtN(weeklyReg.registered)}</td></tr></tbody></table></div>`;
  }
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("key")}</div><h2>Key Registration Schedule</h2></div>${regHtml || `<div class="empty">${icon("key")}<span>Loading registration schedule…</span></div>`}<div class="note mt8">A paired wallet's staking daemon registers these keys by attestation while the wallet is unlocked or the daemon runs. Registration is proven against the bond snapshot of the registration epoch — a bond created after that snapshot cannot register for that window (it votes with per-period keys or waits for the next weekly window). Registered counts are network-wide.</div></div>`;

  // Pairing
  let pair = "";
  pair += krow("Wallet pairing", wl.has_voter_pairing ? `<span class="chip ok">${icon("check")}This wallet is paired with a voter</span>` : `<span class="chip neutral">Not paired</span>`);
  if (ws.mode === "full") {
    pair += `<div class="rowf mt12"><button class="btn btn-primary" onclick="pairLocal()" ${!canPair ? "disabled" : ""}>${icon("link")}Pair the wallet with this tablet's voter</button><button class="btn btn-ghost" onclick="showVoterCode()" ${!canPair ? "disabled" : ""}>${icon("key")}Show pairing code</button><button class="btn btn-ghost" onclick="unpairWallet()" ${!canPair ? "disabled" : ""}>${icon("x")}Unpair</button></div>`;
    pair += `<details class="mt12" ${detAttr("pair-offline")}><summary class="note" style="cursor:pointer">Pair with a voter elsewhere (paste pairing code or use the offline request flow)</summary>
      <div class="field mt8"><label for="vp.code">Pairing code from <code>z0-voter code --address …</code> (contains the pairing secret)</label><input id="vp.code" class="input mono" oninput="S.forms['vp.code']=this.value" value="${esc(S.forms["vp.code"] || "")}"></div>
      <div class="rowf mt8"><button class="btn btn-soft btn-sm" onclick="pairCode()" ${!canPair ? "disabled" : ""}>Pair with code</button><button class="btn btn-ghost btn-sm" onclick="voterRequest()" ${!canPair ? "disabled" : ""}>Offline: create key request</button></div>
      <div class="field mt8"><label for="vp.answer">Voter's answer (from <code>z0-voter answer request answer</code>)</label><textarea id="vp.answer" class="textarea mono" oninput="S.forms['vp.answer']=this.value">${esc(S.forms["vp.answer"] || "")}</textarea></div>
      <div class="rowf mt8"><button class="btn btn-soft btn-sm" onclick="voterImport()" ${!canPair ? "disabled" : ""}>Import answer</button></div>
    </details>`;
    if (!canPair) pair += `<div class="note mt8">${ws.unlocked ? "Unlock the wallet (or wait for the running operation) to change the pairing." : "Unlock the wallet to pair or unpair."}</div>`;
  } else {
    pair += `<div class="note mt8">Pairing is available in wallet mode <b>full</b>. In voting-only or external mode the existing voter keeps running with its key and journal; pair a wallet from the PC wallet.</div>`;
  }
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic violet">${icon("link")}</div><h2>Voter Pairing &amp; Keys</h2></div><div class="rows tight">${pair}</div>
    <div class="note mt8">Pairing stores only the pairing secret/MAC in <code>&lt;wallet&gt;.voter</code>; the voter never holds spending keys or bond secrets. The staking daemon asks the paired voter for weekly public keys (sealed to it) and registers them with the bond's stake secret. Changing the voter address changes the pairing code.</div></div>`;
  return html;
}
function stakingNetwork() {
  const stake = S.node.stake;
  const fin = S.node.finality || (S.status && S.status.finality) || {};
  const n = (S.status && S.status.node) || {};
  if (!stake) return `<div class="card"><div class="loading"><span class="spinner"></span>Loading network staking information…</div></div>`;
  const tally = Array.isArray(stake.tallies) ? stake.tallies : [];
  const bars = tally.slice(-12).map((t) => ({ label: "E" + t.epoch, value: t.eligible_weight > 0 ? (t.weight / t.eligible_weight) * 100 : 0 }));
  const hasBars = bars.length > 0;
  S.charts["netPart"] = { kind: "bar", spec: { bars, fmt: (v) => v.toFixed(0) + "%", maxBar: 34 } };
  const leg = `<span>${icon("bar-chart", "sm")} Attested weight ÷ eligible weight, last ${bars.length} epoch(s)</span>`;
  let html = `<div class="grid g2">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("layers")}</div><h2>Staking Parameters</h2></div>
      <div class="rows tight">
        ${krow("Staking enabled", stake.enabled === false ? `<span class="bad">no</span>` : `<span class="ok">yes</span>`)}
        ${krow("Epoch", fmtN(stake.epoch) + " · " + fmtN(stake.epoch_blocks) + " blocks")}
        ${krow("Attestation window", stake.attestation_window ? fmtN(stake.attestation_window.first_height) + " … " + fmtN(stake.attestation_window.last_height) : "—")}
        ${krow("Eligible weight", stake.eligible_weight != null ? fmtZ0(stake.eligible_weight, 2) : "—")}
        ${krow("Next epoch eligible weight", stake.next_epoch_eligible_weight != null ? fmtZ0(stake.next_epoch_eligible_weight, 2) : "—")}
        ${krow("Open-ended bonds", stake.open_bonds != null ? String(stake.open_bonds) : "—")}
        ${krow("Bonds registered", fmtN(stake.bonds))}
        ${krow("Reward maturity", fmtN(stake.reward_maturity) + " blocks")}
        ${krow("Activation delay", fmtN(stake.activation_epochs) + " epoch(s)")}
        ${krow("Unlock lag", fmtN(stake.unlock_lag_epochs) + " epoch(s) after the request epoch (exit at E+" + (stake.unlock_lag_epochs != null ? Number(stake.unlock_lag_epochs) + 1 : "?") + ")")}
        ${krow("Reserved staking", stake.reserved_staking != null ? fmtZ0(stake.reserved_staking, 2) : "—")}
        ${krow("Pool / slashed", fmtZ0(stake.pool || 0, 2) + " / " + fmtZ0(stake.slashed || 0, 2))}
        ${krow("Total issued", stake.total_issued != null ? fmtZ0(stake.total_issued, 2) : "—")}
        ${krow("Verifier", esc(String(stake.verifier || "—")))}
        ${krow("Checkpoint", `<span class="mono tiny">${esc(shortHash(stake.checkpoint_id || "", 12))}</span>`)}
      </div>
    </div>
    <div class="card chart-card"><div class="card-h"><div class="card-ic blue">${icon("bar-chart")}</div><h2>Participation by Epoch</h2></div>${hasBars ? `<div class="chart-body"><canvas class="chart-canvas" data-chart="netPart" id="netPart"></canvas></div><div class="chart-legend">${leg}</div>` : `<div class="chart-empty">No epoch tallies reported yet.</div>`}</div>
  </div>`;
  // tallies table
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("bar-chart")}</div><h2>Epoch Tallies</h2><span class="card-sub">real on-chain counters from getstakinginfo</span></div><div class="table-wrap"><table class="tbl"><thead><tr><th>Epoch</th><th class="num">Attestations</th><th class="num">Weight</th><th class="num">Eligible</th><th class="num">Participation</th></tr></thead><tbody>${tally.slice().reverse().map((t) => `<tr><td>${esc(String(t.epoch))}</td><td class="num">${fmtN(t.count)}</td><td class="num">${fmtZ0(t.weight, 2)}</td><td class="num">${fmtZ0(t.eligible_weight, 2)}</td><td class="num">${t.eligible_weight > 0 ? ((t.weight / t.eligible_weight) * 100).toFixed(1) + "%" : "—"}</td></tr>`).join("")}</tbody></table></div></div>`;
  // open reward budgets + unbond totals
  const oe = Array.isArray(stake.open_epochs) ? stake.open_epochs : [];
  const ub = Array.isArray(stake.unbond_totals) ? stake.unbond_totals : [];
  html += `<div class="split-even mt16">
    <div class="card"><div class="card-h"><div class="card-ic amber">${icon("coins")}</div><h2>Staking Reward Budgets (open epochs)</h2></div><div class="table-wrap"><table class="tbl"><thead><tr><th>Epoch</th><th class="num">Budget</th><th class="num">Claimed</th><th class="num">Unclaimed</th></tr></thead><tbody>${oe.length ? oe.map((e) => `<tr><td>${esc(String(e.epoch))}</td><td class="num">${fmtZ0(e.budget, 2)}</td><td class="num">${fmtZ0(e.claimed, 2)}</td><td class="num">${fmtZ0(e.unclaimed, 2)}</td></tr>`).join("") : `<tr><td colspan="4" class="mut">no open budgets reported</td></tr>`}</tbody></table></div><div class="note mt8">Claims are embedded in attestation transactions; budgets stay claimable for the protocol's claim window.</div></div>
    <div class="card"><div class="card-h"><div class="card-ic violet">${icon("rotate-ccw")}</div><h2>Network Unbond Totals</h2></div><div class="table-wrap"><table class="tbl"><thead><tr><th>Request epoch</th><th class="num">Bonds</th><th class="num">Weight</th><th>Exit epoch</th><th>Leaves epoch</th></tr></thead><tbody>${ub.length ? ub.map((u) => `<tr><td>${esc(String(u.epoch))}</td><td class="num">${esc(String(u.count))}</td><td class="num">${fmtZ0(u.weight, 2)}</td><td>${esc(String(u.exit_epoch))}</td><td>${esc(String(u.leaves_epoch))}</td></tr>`).join("") : `<tr><td colspan="5" class="mut">no unbond requests reported</td></tr>`}</tbody></table></div><div class="note mt8">Unbond requests network-wide (from getstakinginfo). Unbonding exits E+8 on mainnet and cannot be cancelled.</div></div>
  </div>`;
  // finality summary
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("shield")}</div><h2>Finality Parameters &amp; Weekly Keys</h2></div><div class="grid g2" style="gap:12px"><div class="rows tight">${(() => {
    const p = fin.params || {};
    return krow("Mode", `<span class="chip ${fin.mode && fin.mode !== "none" ? "ok" : "warn"}">${esc(String(fin.mode || "none"))}</span>`) + krow("Stake floor met", fin.stake_floor_met ? `<span class="ok">yes</span>` : `<span class="warn">no</span>`) + krow("Stake denominator", fin.denominator != null ? fmtZ0(fin.denominator, 2) : "—") + krow("Min stake share / bonds", p.min_stake_share != null ? esc(String(p.min_stake_share)) + " · " + fmtN(p.min_stake_bonds) + " bonds" : "—");
  })()}</div><div class="rows tight">${(() => {
    const w = fin.weekly || {};
    const r = w.registration;
    return krow("Weekly keys from", w.from_height != null ? fmtN(w.from_height) : "—") + krow("Week length", w.week_blocks != null ? fmtN(w.week_blocks) + " blocks (7 epochs)" : "—") + krow("Weekly registration", r ? `week ${esc(String(r.week))} · context epoch ${esc(String(r.epoch))} · ${fmtN(r.registered)} registered` : "—") + krow("Current week keys", w.period_keys != null ? fmtN(w.period_keys) + " registered" : "—");
  })()}</div></div></div>`;
  return html;
}
async function loadDaemonLog() {
  try {
    S.extra.wlogs = await getJ("/api/wallet/logs");
    const el = $("dlog");
    if (el) el.innerHTML = `<pre class="code" style="max-height:260px">${esc((S.extra.wlogs && S.extra.wlogs.daemon) || "(empty)")}</pre>`;
  } catch (e) {
    const el = $("dlog");
    if (el) el.innerHTML = `<div class="banner bad">${icon("alert")}<div class="bn-body">${esc(e.message)}</div></div>`;
  }
}
function prettyJson(o) {
  try {
    return JSON.stringify(o, null, 2);
  } catch (e) {
    return String(o);
  }
}
function stakingAdvanced() {
  const ws = walletState();
  const stake = S.node.stake;
  const fin = S.node.finality;
  const vk = S.node.votekeys;
  const wl = S.extra.wlogs || null;
  let html = `<div class="banner info mb12">${icon("terminal")}<div class="bn-body">Raw terminal output and node data live only here. Everything in the other tabs is presented as cards and plain language.</div></div>`;
  html += `<div class="card"><div class="card-h"><div class="card-ic">${icon("terminal")}</div><h2>Staking Daemon Log</h2><span class="sp"></span><button class="btn btn-ghost btn-sm" onclick="loadDaemonLog()">${icon("refresh")}Reload</button></div><pre class="code tall" id="advDaemonLog">${esc(wl ? (wl.daemon || "(empty)") : "Click Reload to load logs/wallet-daemon.log")}</pre>
    <div class="rowf"><button class="btn btn-ghost btn-sm" onclick="download('wallet-daemon.log', (document.getElementById('advDaemonLog')||{textContent:''}).textContent)">${icon("download")}Download log text</button><button class="btn btn-ghost btn-sm" onclick="loadDaemonLog()">${icon("refresh")}Refresh log</button></div></div>`;
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("wallet")}</div><h2>Wallet CLI &amp; Raw Data</h2></div>
    <div class="rowf"><button class="btn btn-soft btn-sm" onclick="showRewardsCli()" ${!ws.unlocked || ws.mode !== "full" || ws.busy ? "disabled" : ""}>${icon("terminal")}Run official z0-wallet rewards</button><button class="btn btn-ghost btn-sm" onclick="ensureBonds(true)" ${!ws.unlocked || ws.mode !== "full" || ws.busy ? "disabled" : ""}>${icon("refresh")}Refresh bonds CLI</button></div>
    <div id="rewCli"></div>
    <details class="mt12" ${detAttr("raw-bonds")}><summary style="cursor:pointer;font-size:13px;font-weight:600">Raw z0-wallet bonds output</summary><pre class="code">${esc(S.bonds ? S.bonds.raw : "(bond list not loaded)")}</pre></details>
    <details class="mt12" ${detAttr("raw-stakinginfo")}><summary style="cursor:pointer;font-size:13px;font-weight:600">getstakinginfo (raw JSON)</summary><pre class="code tall">${esc(stake ? prettyJson(stake) : "(not loaded)")}</pre></details>
    <details class="mt12" ${detAttr("raw-finality")}><summary style="cursor:pointer;font-size:13px;font-weight:600">getfinality (raw JSON)</summary><pre class="code tall">${esc(fin ? prettyJson(fin) : "(not loaded)")}</pre></details>
    <details class="mt12" ${detAttr("raw-votekeys")}><summary style="cursor:pointer;font-size:13px;font-weight:600">getvotekeys (raw JSON)</summary><pre class="code tall">${esc(vk ? prettyJson(vk) : "(not loaded)")}</pre></details>
  </div>`;
  return html;
}

/* ---- staking actions ---- */
function stopDaemonFlow() {
  confirmDlg({ title: "Stop automatic attestations", icon: "square", body: "Stop the staking daemon? No attestations or claims will be made while it is stopped (an epoch without an attestation earns no reward; there is no slashing for being offline).", confirmText: "Stop daemon", danger: true }).then(async (ok) => {
    if (!ok) return;
    try {
      await postJ("/api/wallet/daemon", { action: "stop" });
      toast("Staking daemon stopped", "ok");
      await refreshStatus(true);
      await ensureNodeData(true);
      renderView(true);
    } catch (e) {
      toast(e.message, "bad");
    }
  });
}
function startDaemonFlow() {
  const ws = walletState();
  // v3.2.0: a confirmed typed vote-journal blocker never opens the consent dialog or starts the
  // daemon; the guided Review recovery dialog is the only path instead (typed status only).
  if (vjRecoverable("wallet")) {
    vjOpenReview("wallet");
    return;
  }
  if (ws.restorePending) {
    toast("Signing is locked on this restored installation — confirm the previous device is retired in Settings → Backup & recovery first.", "bad");
    return;
  }
  if (ws.mode !== "full") {
    toast("Automatic attestations need wallet mode full", "bad");
    return;
  }
  if (!ws.unlocked) {
    toast("Unlock the wallet first, then start automatic attestations", "info");
    openUnlockModal();
    return;
  }
  openOverlay(
    `${modalHead("Start automatic attestations", "layers", "Explicit opt-in — the daemon signs attestations and claims for your bonds unattended while this device is online.")}
     <div class="modal-body">
       <div class="banner info mb12">${icon("info")}<div class="bn-body">The official <code>z0-wallet staking-daemon</code> runs in the background and attests for every active bond in each epoch window, claiming rewards automatically.</div></div>
       <ul style="margin:6px 0 10px 18px;padding:0;line-height:1.65">
         <li><b>Restricted signing:</b> the daemon keeps only the staking keystore key in memory — attest, not spend. Spending keys and the passphrase are not kept by it.</li>
         <li><b>Spending is then locked:</b> the dashboard stops the hot wallet, wipes the passphrase and keeps auto-lock active. Send / stake / unbond require unlocking again.</li>
         <li><b>Single signer:</b> never run the same staking keys on two machines — keep your PC wallet closed. Double-signing can forfeit a bond.</li>
         <li>Offline epochs earn no reward (no slashing for being offline). You can stop the daemon or lock the wallet at any time.</li>
       </ul>
       <label class="check"><input type="checkbox" id="daemonConsent" onchange="document.getElementById('daemonStartBtn').disabled=!this.checked"> I understand and want automatic attestations on this device</label>
       <div class="note" id="daemonErr" style="color:var(--red);min-height:18px;margin-top:6px"></div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><span class="sp"></span><button class="btn btn-primary" id="daemonStartBtn" disabled onclick="startDaemonGo()">${icon("layers")}Start automatic attestations</button></div>`,
    "narrow"
  );
}
async function startDaemonGo() {
  const btn = $("daemonStartBtn");
  if (btn) btn.disabled = true;
  const errEl = () => $("daemonErr");
  try {
    const fresh = num(walletState().wl.fresh_secs_left, 0);
    if (fresh <= 1) {
      const ok = await reauth("Confirm your passphrase to start automatic attestations.");
      if (!ok) return;
    }
    await postJ("/api/wallet/daemon", { action: "start", consent: true });
    toast("Automatic attestations started — spending is now locked", "ok");
    S.extra = {};
    S.walletAt = 0;
    closeOverlay();
    await refreshStatus(true);
    await ensureNodeData(true);
    await ensureBonds(false);
    renderView(true);
  } catch (e) {
    if (/reauth required/i.test(e.message || "")) {
      const ok = await reauth("Confirm your passphrase to start automatic attestations.");
      if (ok) {
        try {
          await postJ("/api/wallet/daemon", { action: "start", consent: true });
          toast("Automatic attestations started — spending is now locked", "ok");
          S.extra = {};
          S.walletAt = 0;
          closeOverlay();
          await refreshStatus(true);
          await ensureNodeData(true);
          renderView(true);
          return;
        } catch (e2) {
          toast(e2.message, "bad");
          return;
        }
      }
      return;
    }
    // A failed start may be the first sign of a typed vote-journal blocker: refresh the status
    // and, when the typed status now says recoverable, close the consent dialog and open Review.
    try {
      await refreshStatus(true);
    } catch (e3) {}
    renderView(false);
    if (vjRecoverable("wallet")) {
      closeOverlay();
      vjOpenReview("wallet");
      return;
    }
    if (errEl()) errEl().textContent = e.message;
    else toast(e.message, "bad");
    if (btn) btn.disabled = false;
  }
}
function requireUnlockedFor(action) {
  const ws = walletState();
  if (ws.mode !== "full") {
    toast("This action needs wallet mode full", "bad");
    return false;
  }
  if (ws.watchOnly) {
    toast("Watch-only wallets cannot sign. Use your signing wallet.", "bad");
    return false;
  }
  if (ws.starting) {
    toast("The staking daemon is starting — try again shortly", "info");
    return false;
  }
  if (!ws.unlocked) {
    toast("Unlock the wallet to " + action, "info");
    openUnlockModal();
    return false;
  }
  if (ws.busy) {
    toast("A wallet operation is already running" + (ws.wl && ws.wl.busy_name ? " (" + ws.wl.busy_name + ")" : "") + " — try again shortly", "info");
    return false;
  }
  return true;
}
async function unbondBond(idx) {
  if (!requireUnlockedFor("unbond a bond")) return;
  const b = S.bonds && S.bonds.list.find((x) => x.index === idx);
  const ok = await confirmDlg({
    title: "Unbond bond #" + idx,
    icon: "rotate-ccw",
    danger: true,
    confirmText: "Unbond",
    body: `<div>Submit an unbond request for <b>bond #${esc(String(idx))}${b ? " (" + esc(fmtZ0(b.denom, 2)) + ")" : ""}</b>?</div><ul style="margin:8px 0 0 18px;padding:0"><li>The bond earns until the end of the epoch of the request.</li><li>It then waits the unlock lag (7 epochs on mainnet; exit at E+8).</li><li><b>The request cannot be cancelled.</b></li></ul>`,
  });
  if (!ok) return;
  const j = await runJob({ cmd: "unstake", args: { bond: String(idx), dry_run: false } }, { title: "Unbond bond #" + idx, icon: "rotate-ccw", hint: "Proving and submitting the unbond request…", action: "unbond" });
  if (j && j.exit === 0) {
    toast("Unbond request submitted", "ok");
    await ensureBonds(true);
  }
  renderView(true);
}
function stakeFormArgs() {
  const mode = S.forms["st.mode"] || "amount";
  if (mode === "denom") return { mode, args: { denomination: S.forms["st.denom"] || "100", dry_run: true } };
  return { mode, args: { amount: String(S.forms["st.amount"] || "").trim(), max_bonds: String(S.forms["st.maxb"] || "16").trim(), dry_run: true } };
}
function stakePreviewMatches() {
  const p = S.stakePreview;
  if (!p || !p.ok || !p.args) return false;
  // A resume preview depends only on the explicit resume of the pending stake queue.
  if (p.mode === "resume") return !!(p.args && p.args.resume === true);
  const cur = stakeFormArgs();
  if (p.mode !== cur.mode) return false;
  const ka = Object.keys(p.args).filter((k) => k !== "dry_run").sort();
  const kb = Object.keys(cur.args).filter((k) => k !== "dry_run").sort();
  if (ka.join(",") !== kb.join(",")) return false;
  return ka.every((k) => String(p.args[k]) === String(cur.args[k]));
}
/* One-line summary of a preview that resumes the pending stake queue: plain resume,
   --reconcile-existing (stale queued entries that match a bond already in the wallet dropped)
   or --resume-existing (another bond of the queued amount(s) created anyway). */
function stakeResumeReadyText(p) {
  const a = (p && p.args) || {};
  if (a.reconcile_existing) {
    return /nothing left in the stake queue/i.test((p && p.out) || "")
      ? "Preview ready (reconcile the pending stake queue) — drops the stale queued entries that match an existing bond; nothing left to create."
      : "Preview ready (reconcile the pending stake queue) — drops the stale queued entries that match an existing bond and creates only the remaining queued bond(s) shown below.";
  }
  if (a.resume_existing) return "Preview ready (resume the pending stake queue) — creates another bond of the queued amount(s) even though a bond of that amount already exists.";
  return "Preview ready (resume the pending stake queue) — creates exactly the queued bond(s) shown below.";
}
function stakeConfirmInfo(ws) {
  if (!ws || !ws.unlocked) return { disabled: true, reason: "Wallet locked — unlock it to stake. The spendable balance shown is a cached snapshot.", title: "Unlock the wallet first" };
  if (ws.watchOnly) return { disabled: true, reason: "Watch-only wallets cannot sign or stake.", title: "Watch-only wallet" };
  if (ws.busy) return { disabled: true, reason: "A wallet operation is already running" + (ws.wl && ws.wl.busy_name ? " (" + ws.wl.busy_name + ")" : "") + " — wait for it to finish, then preview again.", title: "Wallet busy" };
  const p = S.stakePreview;
  if (!p && S.stakePreviewStale) return { disabled: true, reason: "The stake inputs changed since the preview — run Preview (dry run) again before confirming.", title: "Preview is out of date" };
  if (!p) return { disabled: true, reason: "Run Preview (dry run) first. Confirm & stake stays disabled until the preview succeeds so no bond can be created blindly.", title: "Preview required" };
  if (!p.ok) return { disabled: true, reason: "Preview failed: " + (p.err || "check the amount/denomination") + " Fix the input and run Preview again.", title: "Preview failed" };
  if (!stakePreviewMatches()) return { disabled: true, reason: "The stake inputs changed since the preview — run Preview (dry run) again before confirming.", title: "Preview is out of date" };
  const resume = p.mode === "resume";
  const rtext = resume ? stakeResumeReadyText(p) : "";
  const cleanOnly = resume && /nothing left to create/.test(rtext);
  const ra = (p && p.args) || {};
  return {
    disabled: false,
    reason: (resume ? rtext : p.mode === "denom" ? "Preview ready (single denomination: one existing note of exactly the bond amount + fee is required; the preview never creates a bond)." : "Preview ready.") +
      (cleanOnly
        ? " Confirm & stake removes the stale queued entries (the existing bond is kept; no bond is created and no proof is generated)."
        : " Confirm & stake asks you to confirm the irreversible bond creation; if the 2-minute passphrase window has expired you will be asked to re-enter your passphrase (or use device lock)."),
    title: resume ? (cleanOnly ? "Clean up the pending stake queue" : ra.reconcile_existing ? "Reconcile the pending stake queue" : ra.resume_existing ? "Resume and create another bond" : "Resume the pending stake queue") : "Create the previewed bond(s)",
  };
}
function refreshStakeState() {
  const ws = walletState();
  const info = stakeConfirmInfo(ws);
  const go = $("stakeGoBtn");
  if (go) {
    go.disabled = info.disabled;
    go.title = info.title || "";
  }
  const note = $("stakeConfirmNote");
  if (note) note.textContent = info.reason;
}
function onStakeInput() {
  const had = !!S.stakePreview;
  S.stakePreview = null;
  S.stakePreviewStale = had || !!S.stakePreviewStale;
  const box = $("stakePreviewBox");
  if (box && had) box.innerHTML = `<div class="note">Inputs changed — run Preview (dry run) again before confirming.</div>`;
  refreshStakeState();
}
function showStakePreviewError(msg) {
  S.stakePreview = { ok: false, err: msg };
  const box = $("stakePreviewBox");
  if (box) box.innerHTML = stakePreviewHtml(S.stakePreview);
  refreshStakeState();
}
function openStakeModal() {
  if (!requireUnlockedFor("stake")) return;
  S.stakeGen = (S.stakeGen || 0) + 1;
  const ws = walletState();
  if (S.stakePreview && S.stakePreview.ok && !stakePreviewMatches()) {
    S.stakePreview = null;
    S.stakePreviewStale = true;
  }
  const mode = S.forms["st.mode"] || "amount";
  const p = S.stakePreview;
  const info = stakeConfirmInfo(ws);
  openOverlay(
    `${modalHead("Stake Z0", "layers", "Open-ended bonds: 100 / 1,000 / 10,000 / 100,000 Z0 per bond, at most 16 bonds. A new bond starts earning from the epoch after it is created.")}
     <div class="modal-body">
       ${availStripHtml("stakeAvail")}
       <div class="rowf mb12"><button class="chip chip-btn ${mode === "amount" ? "on" : ""}" onclick="S.forms['st.mode']='amount';S.stakePreview=null;openStakeModal()">Amount</button><button class="chip chip-btn ${mode === "denom" ? "on" : ""}" onclick="S.forms['st.mode']='denom';S.stakePreview=null;openStakeModal()">Single denomination</button></div>
       ${mode === "amount" ? `<div class="frow"><div class="field"><label for="st.amount">Amount to stake (Z0)</label><input id="st.amount" class="input" inputmode="decimal" oninput="S.forms['st.amount']=this.value;onStakeInput()" value="${esc(S.forms["st.amount"] || "")}" placeholder="e.g. 100"></div><div class="field"><label for="st.maxb">Max bonds (1–16)</label><input id="st.maxb" class="input" inputmode="numeric" oninput="S.forms['st.maxb']=this.value;onStakeInput()" value="${esc(S.forms["st.maxb"] || "16")}"></div></div>` : `<div class="frow"><div class="field"><label for="st.denom">Denomination</label><select id="st.denom" class="select" onchange="S.forms['st.denom']=this.value;onStakeInput()"><option value="100" ${(S.forms["st.denom"] || "100") === "100" ? "selected" : ""}>100 Z0</option><option value="1000" ${S.forms["st.denom"] === "1000" ? "selected" : ""}>1,000 Z0</option><option value="10000" ${S.forms["st.denom"] === "10000" ? "selected" : ""}>10,000 Z0</option><option value="100000" ${S.forms["st.denom"] === "100000" ? "selected" : ""}>100,000 Z0</option></select></div><div class="note" style="align-self:end;padding-bottom:10px">Needs one existing note of exactly the denomination plus the fee. Preview (dry run) checks this and never creates or broadcasts a bond.</div></div>`}
       <div class="banner warn mt12">${icon("alert")}<div class="bn-body">Funds leave your available balance and are locked in the bond(s). Unbonding exits 7 epochs after the request epoch and cannot be cancelled. Estimated rewards vary with participation — no return is promised.</div></div>
       ${S.bonds && S.bonds.queueCount ? `<div class="banner warn mt12">${icon("alert")}<div class="bn-body"><b>Unfinished stake:</b> ${esc(S.bonds.queueLine)} — a new stake is refused until these are created; choose <b>Resume pending stake</b> below after Preview.</div></div>` : ""}
       <div id="stakePreviewBox" class="mt12">${p ? stakePreviewHtml(p) : `<div class="note">No preview yet — choose the amount or single denomination, then choose Preview (dry run).</div>`}</div>
       <div class="note mt8" id="stakeConfirmNote">${esc(info.reason)}</div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Cancel</button><span class="sp"></span><button class="btn btn-ghost" id="stakePrevBtn" onclick="previewStakeModal()" ${ws.busy ? 'disabled title="Another wallet operation is running"' : ""}>${icon("eye")}Preview (dry run)</button><button class="btn btn-primary" id="stakeGoBtn" onclick="confirmStakeModal()" ${info.disabled ? "disabled" : ""} title="${esc(info.title || "")}">${icon("layers")}Confirm &amp; stake…</button></div>`,
    "wide"
  );
}
function stakePreviewHtml(p) {
  const locked = !p.ok && /wallet is locked|unlock/i.test(p.err || "");
  // A preview refused because the wallet still holds an unfinished stake queue offers the
  // explicit resume preview (never offered again for a failed resume preview).
  const resume = !p.ok && p.mode !== "resume" && /stake queue/i.test(p.err || "");
  // A resume refused because a queued entry matches a live bond already in the wallet (a legacy
  // drifted queue): offer the two explicit resolutions instead of guessing which bond it is.
  const ambig = !p.ok && p.mode === "resume" && /already holds bond/i.test(p.err || "");
  const ambigHtml = ambig
    ? `<div class="note mt8">Choose how to resolve the queue: <b>Drop stale queued entries</b> treats the queued entries that match the bond already in the wallet as already created, removes them (the existing bond is kept) and previews the rest; <b>Create the queued bond(s) anyway</b> keeps the queue and creates another bond of the queued amount(s) even though one already exists.</div><div class="mt8"><button class="btn btn-soft btn-sm" id="stakeReconcileBtn" onclick="previewStakeResume('reconcile')">${icon("rotate-ccw")}Drop stale queued entries (existing bonds kept)</button> <button class="btn btn-soft btn-sm" id="stakeExistingBtn" onclick="previewStakeResume('existing')">${icon("layers")}Create the queued bond(s) anyway</button></div>`
    : "";
  let ready;
  if (p.mode === "resume") {
    const text = stakeResumeReadyText(p);
    ready = /nothing left to create/.test(text)
      ? `<b>${esc(text)}</b> Nothing has been changed yet: <b>Confirm &amp; stake</b> removes the stale queued entries (the existing bond is kept; no bond is created and no proof is generated).`
      : `<b>${esc(text)}</b> Nothing has been proven or submitted yet. Review the plan, then <b>Confirm &amp; stake</b>. The proof is generated with <code>sa2-prover</code> and may take several minutes; the staking daemon is paused while a signed operation runs and restarted afterwards.`;
  } else {
    ready = `<b>Preview ready</b> — nothing has been proven or submitted. Review the planned bond(s) and fee, then <b>Confirm &amp; stake</b>. The proof is generated with <code>sa2-prover</code> and may take several minutes; the staking daemon is paused while a signed operation runs and restarted afterwards.${p.mode === "denom" ? " Single-denomination dry runs only validate the existing exact note; they never create a bond." : ""}`;
  }
  return `${p.ok ? `<div class="banner ok">${icon("check-circle")}<div class="bn-body">${ready}</div></div>` : `<div class="banner bad">${icon("alert")}<div class="bn-body"><b>Preview failed</b> — ${esc(p.err || "Preview failed")}${locked ? `<div class="mt8"><button class="btn btn-soft btn-sm" onclick="closeOverlay();openUnlockModal()">${icon("unlock")}Unlock wallet</button></div>` : ""}${resume ? `<div class="mt8"><button class="btn btn-soft btn-sm" id="stakeResumeBtn" onclick="previewStakeResume()">${icon("rotate-ccw")}Resume pending stake (dry run preview)</button></div>` : ""}${ambigHtml}</div></div>`}${p.out ? `<pre class="code" style="max-height:220px">${esc(p.out)}</pre>` : ""}`;
}
/* Resume the persisted unfinished stake queue as a dry-run preview. `kind`: undefined = plain
   resume; "reconcile" = reconcile_existing (drop queued entries that match a bond already in the
   wallet, then resume the rest); "existing" = resume_existing (create the queued bond(s) anyway).
   dry_run is added by this preview call only, never by the confirm action. Like
   previewStakeModal, the buttons are disabled and the preview box shows a spinner while the job
   runs, and the result is dropped if the dialog was closed or reopened meanwhile (S.stakeGen). */
async function previewStakeResume(kind) {
  const how = kind === "reconcile" ? "reconcile" : kind === "existing" ? "existing" : "resume";
  const args = { resume: true, dry_run: true };
  if (how === "reconcile") args.reconcile_existing = true;
  if (how === "existing") args.resume_existing = true;
  S.stakePreviewStale = false;
  const gen = (S.stakeGen = (S.stakeGen || 0) + 1);
  const box = $("stakePreviewBox");
  const btn = $("stakePrevBtn");
  const go = $("stakeGoBtn");
  if (go) go.disabled = true;
  if (btn) btn.disabled = true;
  if (box) box.innerHTML = `<div class="loading"><span class="spinner"></span>${how === "reconcile" ? "Checking the queued stake entries against the bonds already in this wallet (dry run — nothing changed or created)…" : "Planning the queued bond(s) (dry run — nothing created or submitted)…"}</div>`;
  const j = await quietJob({ cmd: "stake", args });
  await refreshWalletIdle(5000);
  // Closed or reopened while the preview ran: never write into another form.
  if ((S.stakeGen || 0) !== gen) return;
  const box2 = $("stakePreviewBox");
  if (!box2) return;
  const a = { resume: true };
  if (how === "reconcile") a.reconcile_existing = true;
  if (how === "existing") a.resume_existing = true;
  S.stakePreview = j && j.exit === 0 ? { ok: true, mode: "resume", args: a, out: j.out || "" } : { ok: false, mode: "resume", err: (j && (j.err || j.out)) || "Preview failed" };
  box2.innerHTML = stakePreviewHtml(S.stakePreview);
  if (btn) btn.disabled = false;
  refreshStakeState();
}
/* Bond amounts listed on the CLI's `pending stake queue: ... will be created first: ...` line. */
function pendingAmountsFrom(text) {
  const out = [];
  for (const line of String(text || "").split("\n")) {
    const m = line.match(/^pending stake queue:.*?:\s*(.*)$/);
    if (!m) continue;
    const re = /(\d+)\s*x\s*([0-9.]+)\s*Z0/g;
    let g;
    while ((g = re.exec(m[1]))) {
      const n = Math.min(64, +g[1]);
      const a = parseFloat(g[2]);
      if (isFinite(a) && n > 0) for (let i = 0; i < n; i++) out.push(a);
    }
  }
  return out;
}
async function previewStakeModal() {
  S.stakePreviewStale = false;
  const cur = stakeFormArgs();
  const mode = cur.mode;
  if (mode === "amount") {
    const amount = cur.args.amount;
    if (!/^\d+(\.\d{1,8})?$/.test(amount) || parseFloat(amount) <= 0) {
      toast("Enter an amount in Z0", "bad");
      showStakePreviewError("Enter a positive amount in Z0 (up to 8 decimals).");
      return;
    }
    if (!/^\d+$/.test(cur.args.max_bonds) || +cur.args.max_bonds < 1 || +cur.args.max_bonds > 16) {
      toast("Max bonds must be between 1 and 16", "bad");
      showStakePreviewError("Max bonds must be a whole number between 1 and 16.");
      return;
    }
  }
  const args = Object.assign({}, cur.args);
  const box = $("stakePreviewBox");
  const btn = $("stakePrevBtn");
  const go = $("stakeGoBtn");
  const gen = (S.stakeGen = (S.stakeGen || 0) + 1);
  if (go) go.disabled = true;
  if (box) box.innerHTML = `<div class="loading"><span class="spinner"></span>Planning bonds and checking available notes (dry run — nothing created or submitted)…</div>`;
  if (btn) btn.disabled = true;
  const j = await quietJob({ cmd: "stake", args });
  // Refresh status after the preview: the server clears the busy flag before reporting the job
  // complete, and this removes any stale busy_job the browser polled during the preview so a
  // successful preview enables Confirm immediately (no close/reopen needed).
  await refreshWalletIdle(5000);
  // Closed or reopened (or another preview started) while this ran: drop the result.
  if ((S.stakeGen || 0) !== gen) return;
  const box2 = $("stakePreviewBox");
  if (!box2) return;
  S.stakePreview = j && j.exit === 0 ? { ok: true, mode, args, out: j.out || "" } : { ok: false, mode, err: (j && (j.err || j.out)) || "Preview failed" };
  box2.innerHTML = stakePreviewHtml(S.stakePreview);
  if (btn) btn.disabled = false;
  refreshStakeState();
}
async function confirmStakeModal() {
  if (S.submitGuard) return;
  S.submitGuard = true;
  try {
    const ws = walletState();
    const info = stakeConfirmInfo(ws);
    if (info.disabled) {
      toast(info.reason, "bad");
      refreshStakeState();
      return;
    }
    const p = S.stakePreview;
    const denom = p.mode === "denom";
    const resume = p.mode === "resume";
    const pa = p.args || {};
    const reconcile = resume && !!pa.reconcile_existing;
    const existing = resume && !!pa.resume_existing;
    const nothingLeft = reconcile && /nothing left in the stake queue/i.test(p.out || "");
    const ok = await confirmDlg({
      title: nothingLeft ? "Confirm stale queue cleanup" : reconcile ? "Confirm reconcile of the pending stake" : existing ? "Confirm resume (another bond of the same amount)" : resume ? "Confirm resume of the pending stake" : "Confirm stake",
      icon: "layers",
      danger: true,
      confirmText: nothingLeft ? "Remove stale queued entries" : reconcile ? "Reconcile and create bond(s)" : resume ? "Resume and create bond(s)" : denom ? "Create bond now" : "Stake now",
      body: `<div>${
        nothingLeft
          ? "Remove the stale queued stake entries that match a bond already in this wallet? The existing bond is kept; <b>no bond is created</b> and nothing is submitted or proven — only the wallet's stake queue is saved without those entries."
          : existing
            ? "Resume the unfinished stake queue and create the queued bond(s) shown in the preview even though a bond of that amount <b>already exists</b> in this wallet? This creates <b>another bond of the queued amount(s)</b>. <b>Funds leave your available balance</b> and are locked; activation is at the next epoch; unbonding exits 7 epochs after the request epoch and cannot be cancelled."
            : reconcile
              ? "Reconcile the unfinished stake queue: the queued entries that match a bond already in the wallet are removed (the existing bond is kept) and only the remaining queued bond(s) shown in the preview are created with the official staking command? <b>Funds leave your available balance</b> and are locked; activation is at the next epoch; unbonding exits 7 epochs after the request epoch and cannot be cancelled."
              : `${resume ? "Resume the unfinished stake queue and create the queued bond(s) shown in the preview with the official staking command? " : "Create the bond(s) shown in the preview with the official staking command? "}<b>Funds leave your available balance</b> and are locked; activation is at the next epoch; unbonding exits 7 epochs after the request epoch and cannot be cancelled.${denom ? " Single denomination uses one existing note of exactly the bond amount plus fee and cannot be undone." : ""}`
      }</div><pre class="code" style="max-height:130px">${esc(p.out || "")}</pre>`,
    });
    if (!ok) return;
    const args = Object.assign({}, p.args);
    delete args.dry_run;
    const planAmounts = pendingAmountsFrom(p.out || "").concat(opPlanAmountsFromText(p.out || ""));
    const bondsTotal = resume ? planAmounts.length : planAmounts.length || (String(p.out || "").match(/in\s+(\d+)\s+bond\(s\)/) ? +RegExp.$1 : null);
    const j = await runJob({ cmd: "stake", args }, {
      title: nothingLeft ? "Clean up pending stake" : resume ? "Resume pending stake" : "Stake",
      icon: "layers",
      hint: nothingLeft
        ? "Removing the stale queued stake entries. The staking daemon is paused while this runs and restarted automatically afterwards; progress stays visible in the operation card if you close this window."
        : resume
          ? "Resuming the pending stake queue: proving and submitting the queued bond transaction(s). The staking daemon is paused while this runs and restarted automatically afterwards; progress stays visible in the operation card if you close this window."
          : "Proving and submitting the bond transaction(s). The staking daemon is paused while this runs and restarted automatically afterwards; progress stays visible in the operation card if you close this window.",
      action: "stake",
      meta: { planAmounts, bondsTotal, bondDenom: planAmounts.length ? planAmounts[0] : null },
    });
    S.stakePreview = null;
    if (j && j.exit === 0) {
      S.walletErr = null;
    } else if (j) {
      toast("Stake was not submitted — see the failure reason in the operation details", "bad");
    }
    renderView(true);
  } finally {
    S.submitGuard = false;
  }
}
function openManageBonds() {
  if (!requireUnlockedFor("manage bonds")) return;
  const ws = walletState();
  openOverlay(
    `${modalHead("Manage bonds", "sliders", "Unstake ends bonds (irreversible request), withdraw returns principal once the exit wait is over, recover rebuilds the local staking keystore after a restore.")}
     <div class="modal-body">
       <h3 style="font-size:13px;margin:0 0 8px">Unstake (unbond request)</h3>
       <div class="frow3"><div class="field"><label for="un.bond">Bond index</label><input id="un.bond" class="input" inputmode="numeric" oninput="S.forms['un.bond']=this.value" value="${esc(S.forms["un.bond"] || "")}" placeholder="e.g. 0"></div><div class="field"><label for="un.amount">…or amount (Z0)</label><input id="un.amount" class="input" inputmode="decimal" oninput="S.forms['un.amount']=this.value" value="${esc(S.forms["un.amount"] || "")}" placeholder="e.g. 100"></div><div class="field"><label>…or all bonds</label><label class="check" style="min-height:42px"><input type="checkbox" ${S.forms["un.all"] ? "checked" : ""} onchange="S.forms['un.all']=this.checked"> unstake all</label></div></div>
       <div class="rowf mt12"><button class="btn btn-ghost" onclick="doUnstakeFromModal(true)">${icon("eye")}Preview (dry run)</button><button class="btn btn-danger" onclick="doUnstakeFromModal(false)">${icon("rotate-ccw")}Unstake…</button></div>
       <div class="note mt8">Unstake ends open-ended bonds: the bond still attests through the epoch of the request, then waits the unlock lag (7 epochs on mainnet), after which <b>withdraw</b> returns the principal (minus fee). A request cannot be cancelled.</div>
       <h3 style="font-size:13px;margin:16px 0 8px">Withdraw &amp; recover</h3>
       <div class="rowf"><button class="btn btn-soft" onclick="doWithdrawFromModal()">${icon("download")}Withdraw ready bonds…</button><button class="btn btn-ghost" onclick="doRecoverBondsFromModal()">${icon("rotate-ccw")}Recover bonds (after restore)…</button></div>
       <div class="note mt8">Withdraw exits every bond whose unlock wait is over and returns its principal (minus fee). Recover scans the public bond registry for this wallet's bonds and rebuilds the local staking keystore (used after restoring a wallet from a phrase or backup).</div>
       <div id="manageOut" class="mt12"></div>
     </div>
     <div class="modal-foot"><button class="btn btn-ghost" onclick="closeOverlay()">Close</button></div>`,
    "wide"
  );
}
async function doUnstakeFromModal(dry) {
  const all = !!S.forms["un.all"];
  const bond = String(S.forms["un.bond"] || "").trim();
  const amount = String(S.forms["un.amount"] || "").trim();
  const args = { dry_run: !!dry };
  if (all) args.all = true;
  else if (bond) args.bond = bond;
  else if (amount) args.amount = amount;
  else {
    toast("Choose a bond index, an amount or all", "bad");
    return;
  }
  if (!dry) {
    const what = all ? "ALL open bonds" : bond ? "bond #" + bond : amount + " Z0 (whole bonds)";
    const ok = await confirmDlg({ title: "Confirm unstake", icon: "rotate-ccw", danger: true, confirmText: "Unstake", body: `Submit an unbond request for <b>${esc(what)}</b>? The bond earns until the end of this epoch, then waits 7 epochs; the request cannot be cancelled.` });
    if (!ok) return;
  }
  const j = await runJob({ cmd: "unstake", args }, { title: dry ? "Preview unstake (dry run)" : "Unstake", icon: "rotate-ccw", hint: dry ? "Checking the request — nothing proven or submitted" : "Proving and submitting the unbond request…", action: "unstake" });
  const out = $("manageOut");
  if (out && j) out.innerHTML = `<pre class="code" style="max-height:200px">${esc((j.out || "") + (j.err ? "\n" + j.err : ""))}</pre>`;
  if (!dry && j && j.exit === 0) {
    toast("Unstake submitted", "ok");
    await ensureBonds(true);
  }
}
async function doWithdrawFromModal() {
  const ok = await confirmDlg({ title: "Withdraw", icon: "download", confirmText: "Withdraw", body: "Exit every bond whose unlock wait is over and return its principal (minus fee) to the wallet? Proof generation may take several minutes." });
  if (!ok) return;
  const j = await runJob({ cmd: "withdraw", args: {} }, { title: "Withdraw ready bonds", icon: "download", hint: "Proving and submitting the exit(s)…", action: "withdraw" });
  if (j && j.exit === 0) {
    toast("Withdraw submitted", "ok");
    await ensureBonds(true);
  }
}
async function doRecoverBondsFromModal() {
  const ok = await confirmDlg({ title: "Recover bonds", icon: "rotate-ccw", confirmText: "Recover", body: "Scan the public bond registry for this wallet's bonds and rebuild the local staking keystore (used after restoring a wallet from a phrase or backup). Continue?" });
  if (!ok) return;
  const j = await runJob({ cmd: "recover-bonds", args: {} }, { title: "Recover bonds", icon: "rotate-ccw", hint: "Looking up this wallet's bonds…", action: "recover bonds" });
  if (j && j.exit === 0) {
    await ensureBonds(true);
  }
}
/* voting / pairing actions */
async function pairLocal() {
  if (!requireUnlockedFor("pair")) return;
  const ok = await confirmDlg({ title: "Pair wallet with voter", icon: "link", confirmText: "Pair", body: "Pair this wallet with the voter running on this tablet? The voter will hold the weekly voting keys; the staking daemon registers them each week while the wallet is unlocked." });
  if (!ok) return;
  const j = await runJob({ cmd: "voter-pair-local", args: {} }, { title: "Pair wallet with voter", icon: "link", hint: "Generating a private pairing file and pairing…", action: "pair" });
  if (j && j.exit === 0) {
    toast("Wallet paired with voter", "ok");
    await refreshStatus(true);
  }
}
async function pairCode() {
  if (!requireUnlockedFor("pair")) return;
  const code = String(S.forms["vp.code"] || "").trim();
  if (!code) {
    toast("Paste the pairing code", "bad");
    return;
  }
  const ok = await confirmDlg({ title: "Pair with code", icon: "link", confirmText: "Pair", body: "Pair the wallet with the voter identified by this pairing code?" });
  if (!ok) return;
  const j = await runJob({ cmd: "voter-pair", args: { code } }, { title: "Pair with voter code", icon: "link", hint: "Verifying and storing the pairing…", action: "pair" });
  if (j && j.exit === 0) {
    S.forms["vp.code"] = "";
    toast("Wallet paired", "ok");
    await refreshStatus(true);
  }
}
async function showVoterCode() {
  // F066: the pairing code is a pairing secret — require an unlocked, non-busy spending wallet
  // and a fresh passphrase confirmation (the existing reauth dialog re-prompts when expired).
  if (!requireUnlockedFor("show the pairing code")) return;
  try {
    const r = await withFresh(() => postJ("/api/wallet/cmd", { cmd: "voter-code", args: {} }), "show the voter pairing code");
    if (r && r.code) {
      openOverlay(`${modalHead("Voter pairing code", "key", "Contains the pairing secret for this tablet's voter. Enter it only in your own wallet (on this device or a trusted PC). It is not written to the dashboard's own logs; log text shown in the UI or APIs is redacted. Treat it like a password.")}<div class="modal-body"><pre class="code" id="voterCode">${esc(r.code)}</pre></div><div class="modal-foot"><button class="btn btn-soft" onclick="copySensitiveText(document.getElementById('voterCode').textContent, 'Voter pairing code', this)">${icon("shield-plain")}Copy securely</button><button class="btn btn-ghost" onclick="closeOverlay()">Close</button></div>`, "wide", true);
    } else if (r && r.error) toast(r.error, "bad");
  } catch (e) {
    toast(e.message, "bad");
  }
}
async function unpairWallet() {
  if (!requireUnlockedFor("unpair")) return;
  const ok = await confirmDlg({ title: "Unpair wallet", icon: "x", danger: true, confirmText: "Unpair", body: "Forget the paired voter? The staking daemon will register its own weekly keys again while unlocked." });
  if (!ok) return;
  const j = await runJob({ cmd: "voter-unpair", args: {} }, { title: "Unpair", icon: "x", hint: "Removing the pairing…", action: "unpair" });
  if (j && j.exit === 0) {
    toast("Unpaired", "ok");
    await refreshStatus(true);
  }
}
async function voterRequest() {
  if (!requireUnlockedFor("create a voter key request")) return;
  const j = await runJob({ cmd: "voter-request", args: {} }, { title: "Offline key request", icon: "key", hint: "Writing a key request for the paired voter…", download: "voter-key-request.txt", action: "create the request" });
  if (j && j.exit === 0) toast("Request created — answer it with z0-voter answer, then import the answer", "ok");
}
async function voterImport() {
  if (!requireUnlockedFor("import the voter answer")) return;
  const answer = String(S.forms["vp.answer"] || "").trim();
  if (!answer) {
    toast("Paste the voter's answer", "bad");
    return;
  }
  const j = await runJob({ cmd: "voter-import", args: { answer } }, { title: "Import voter answer", icon: "key", hint: "Installing the weekly keys…", action: "import the answer" });
  if (j && j.exit === 0) {
    S.forms["vp.answer"] = "";
    toast("Answer imported", "ok");
    await refreshStatus(true);
  }
}
function showRewardsCli() {
  runJob({ cmd: "rewards", args: {} }, { title: "z0-wallet rewards", icon: "terminal", hint: "Reading the reward account of this wallet's address…", action: "run the rewards command" }).then((j) => {
    if (j && j.out) {
      const el = $("rewCli");
      if (el) el.innerHTML = `<pre class="code">${esc(j.out)}</pre>`;
    }
  });
}

/* ------------------------------------------------------------------------------------------------
   15. REWARDS
   ------------------------------------------------------------------------------------------------ */
function formOr(key, def) {
  return S.forms[key] !== undefined ? S.forms[key] : def;
}
function findTransferIndex(t) {
  const tr = (S.extra.transfers && S.extra.transfers.transfers) || [];
  return tr.findIndex((x) => x.type === t.type && x.height === t.height && x.amount === t.amount && x.kind === t.kind && x.commitment === t.commitment);
}
function viewRewards() {
  const s = S.status || {};
  const ws = walletState();
  const wl = ws.wl;
  const rd = rewardsData();
  const bal = S.extra.balance || wl.balance || null;
  const rew = S.extra.reward || null;
  let html = pageHead("Rewards", "See where every reward comes from: staking attestations, mining credits and reward-account claims.", "");
  html += `<div class="banner info mb12">${icon("info")}<div class="bn-body"><b>How rewards work:</b> <b>staking rewards</b> are minted inside the attestation transaction of each epoch (the staking daemon claims them automatically while it runs) and arrive as reward notes after the reward maturity. <b>Mining rewards</b> are pool credits held by the node in a reward account and turned into a note by an official claim request. <b>Finality voting pays no separate reward</b> under the current protocol. No figure here is a promise.</div></div>`;
  // v3.2.0: the same wallet snapshot summary as Overview and Wallet (rewards are subsets of
  // the total snapshot and are not added again).
  html += rewardsSnapshotHtml();
  if (ws.mode === "voting-only") {
    return html + `<div class="card"><div class="empty">${icon("gift")}<b>Wallet mode is voting-only</b><span>Reward notes belong to the wallet address. Enable the wallet (full or watch-only) to see them here, or check your PC wallet.</span><button class="btn btn-primary" onclick="openTab('settings','wallet')">Wallet settings</button></div></div>`;
  }
  if (!ws.exists) return html + `<div class="card"><div class="empty">${icon("wallet")}<b>No wallet yet</b><span>Create or import a wallet to see rewards.</span><button class="btn btn-primary" onclick="openTab('wallet')">Open wallet</button></div></div>`;
  if (!ws.unlocked) html += `<div class="banner warn mb12">${icon("lock")}<div class="bn-body"><b>The wallet is locked${ws.stakingLocked ? " for spending (automatic attestations keep running)" : ""}.</b> Unlock to load reward notes and the reward account. Recorded staking rewards from the last snapshot: ${rd.recorded != null ? fmtZ0(rd.recorded, 6) : "—"}. <button class="link-btn" onclick="openUnlockModal()">Unlock wallet</button></div></div>`;
  const immatureAll = rd.hasTransfers ? rd.immatureStaking + rd.minerImmature : bal ? num(bal.immature) : null;
  const matureStaking = rd.hasTransfers ? rd.matureStaking : null;
  const claimable = rew ? num(rew.claimable) : null;
  html += `<div class="stats">
    ${statCard({ icon: "gift", k: "Lifetime Recorded Staking Rewards", v: rd.recorded != null ? fmtZ0(rd.recorded, 6) : "—", s: rd.recordedNoteCount != null ? rd.recordedNoteCount + " attestation note" + (rd.recordedNoteCount === 1 ? "" : "s") : ws.unlocked ? "loading notes…" : "unlock for note details", tone: "" })}
    ${statCard({ icon: "clock", k: "Immature Rewards", v: immatureAll != null ? fmtZ0(immatureAll, 6) : "—", s: "staking + mining notes below maturity", tone: "amber" })}
    ${statCard({ icon: "check-circle", k: "Mature Staking Rewards", v: matureStaking != null ? fmtZ0(matureStaking, 6) : "—", s: rewardMaturity() != null ? "maturity " + fmtN(rewardMaturity()) + " blocks" : "maturity not loaded", tone: "blue" })}
    ${statCard({ icon: "coins", k: "Claimable Mining Credits", v: claimable != null ? fmtZ0(claimable, 8) : "—", s: rew ? (rew.registered ? "reward account registered" : "reward account not registered") : ws.unlocked ? "loading reward account…" : "unlock to load", tone: "violet" })}
  </div>`;

  // charts
  const bars = rd.byEpoch.map((e) => ({ label: e.epoch === "?" ? "—" : "E" + e.epoch, value: e.value / ATOM }));
  const hasBars = bars.length > 0;
  S.charts["rwEpoch"] = { kind: "bar", spec: { bars, fmt: (v) => (v >= 100 ? v.toFixed(0) : v.toFixed(2)) } };
  // cumulative by height
  const sorted = rd.staking.slice().sort((a, b) => (a.height || 0) - (b.height || 0));
  let cum = 0;
  const useTime = estTime(sorted.length ? sorted[0].height : null) != null;
  const cumPoints = sorted.map((t) => {
    cum += num(t.amount) || 0;
    return [useTime ? estTime(t.height) : num(t.height), cum / ATOM];
  });
  S.charts["rwCum"] = { kind: "line", spec: { series: [{ points: cumPoints, color: chartColors().em, fill: true }], leftFmt: (v) => v.toFixed(2) + " Z0", xFmt: useTime ? undefined : (v) => "#" + fmtN(Math.round(v)), zero: true } };
  const rewEmpty = rd.hasTransfers ? `<b>No staking rewards recorded yet</b><span>Rewards appear here after an attestation for an epoch is included in a block. The daemon claims automatically while it runs.</span>` : ws.unlocked ? `<span class="spinner"></span><span>Loading reward notes…</span>` : `<b>Rewards locked</b><span>Unlock the wallet to load individual notes.</span>`;
  html += `<div class="grid g2 mt16">
    ${chartCard("rwEpoch", "Rewards by Epoch", "gift", "", hasBars, rewEmpty, `<span>${icon("gift", "sm")} Staking reward notes grouped by epoch</span><span style="color:var(--fg-2);font-weight:600">Total ${rd.recorded != null ? fmtZ0(rd.recorded, 6) : "—"}</span>`, "")}
    ${chartCard("rwCum", "Cumulative Staking Earnings", "bar-chart", "", cumPoints.length >= 2, rd.hasTransfers ? `<b>Collecting earnings history</b><span>Needs at least two reward notes to draw the cumulative line.</span>` : rewEmpty, `<span>${icon("activity", "sm")} Cumulative recorded staking rewards${useTime ? "" : " by block height"}</span>`, "blue")}
  </div>`;

  // reward history table
  let histRows = "";
  if (rd.staking.length) {
    histRows = rd.staking
      .map((t) => {
        const idx = findTransferIndex(t);
        const status = t.matured ? `<span class="chip ok">Mature</span>` : `<span class="chip warn">Immature · ${fmtN(t.blocksToMature)} blocks left</span>`;
        return `<tr class="click" onclick="openTxDetail(${idx})"><td>${t.epoch != null ? "Epoch " + esc(String(t.epoch)) : "—"}</td><td>${fmtN(t.height)}<div class="tiny mut">${esc(fmtEstTime(t.height))}</div></td><td class="num strong ok">+${esc(fmtZ0(t.amount, 8))}</td><td class="num">${fmtN(t.confirmations)}</td><td style="min-width:120px"><div class="prog-wrap"><div class="prog-meta"><span>${Math.round((t.progress || 0) * 100)}%</span><span>${t.maturity ? fmtN(t.maturity) + " blocks" : ""}</span></div><div class="prog ${t.matured ? "" : "amber"} sm"><i style="width:${(t.progress || 0) * 100}%"></i></div></div></td><td>${status}</td><td>${t.spent ? `<span class="chip neutral">spent</span>` : `<span class="chip ok">unspent</span>`}</td></tr>`;
      })
      .join("");
  }
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("activity")}</div><h2>Reward History</h2><span class="card-sub">staking rewards (attestation claims)</span></div>${rd.staking.length ? `<div class="table-wrap"><table class="tbl"><thead><tr><th>Epoch</th><th>Block / time (≈)</th><th class="num">Amount</th><th class="num">Confs</th><th>Maturity progress</th><th>Status</th><th>Note</th></tr></thead><tbody>${histRows}</tbody></table></div>` : rd.hasTransfers ? `<div class="empty">${icon("gift")}<b>No staking reward notes yet</b><span>When the staking daemon attests for an epoch and the claim is mined, the note appears here with its maturity progress.</span></div>` : `<div class="empty">${icon("lock")}<b>Reward notes need the unlocked wallet</b><span>Unlock the wallet to load the individual reward notes.</span></div>`}<div class="note mt8">Maturity: a reward note is spendable once <code>block height + ${esc(String(rewardMaturity() || "maturity"))} ≤ tip</code>. Rows open the full transaction detail.</div></div>`;

  // reward account + mining rewards + explanation
  let ra = "";
  if (!rew) ra = `<div class="note">${ws.unlocked ? `<span class="spinner"></span> Loading reward account…` : "Unlock the wallet to load the reward account."}</div>`;
  else if (rew.supported === false) ra = `<div class="note">This network has no reward accounts.</div>`;
  else if (rew.registered === false) ra = `<div class="note">This wallet's short address is not registered in the reward registry yet. Mining credits need a registered address (registration happens with incoming funds or via <code>z0-wallet register_address</code>).</div>`;
  else {
    const credits = (rew.credits || []).slice().reverse();
    ra = `<div class="rows tight">${krow("Total credits", fmtZ0(rew.total || 0, 8))}${krow("Claimable now", `<span class="${rew.claimable > 0 ? "ok" : "mut"}">${fmtZ0(rew.claimable || 0, 8)}</span>`)}${krow("Maturity", fmtN(rew.maturity_blocks) + " blocks")}</div>
      ${credits.length ? `<div class="table-wrap mt8"><table class="tbl"><thead><tr><th>Block</th><th class="num">Credit</th><th>Claimable from</th></tr></thead><tbody>${credits.map((c) => `<tr><td>${fmtN(c.height)}</td><td class="num">${esc(fmtZ0(c.atoms, 8))}</td><td>${c.claimable_from != null ? fmtN(c.claimable_from) : "—"}</td></tr>`).join("")}</tbody></table></div>` : `<div class="note mt8">No credits yet — pool mining pays confirmed blocks to your reward address as credits here.</div>`}
      <div class="rowf mt12"><button class="btn btn-primary" onclick="claimRewardsAction()" ${!ws.unlocked || ws.watchOnly || ws.busy || !(rew.claimable > 0) ? "disabled" : ""}>${icon("coins")}Claim ${esc(fmtZ0(rew.claimable || 0, 6))}…</button></div>
      <div class="note mt8">The claim turns all mature credits into one note to this wallet through an official claim request. The request is held in the node's memory (not relayed; lost on restart) and is included in the next block template that node serves or mines.</div>`;
  }
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic amber">${icon("coins")}</div><h2>Reward Account — Mining Credits</h2></div>${ra}</div>
    <div class="card"><div class="card-h"><div class="card-ic violet">${icon("hammer")}</div><h2>Mining Rewards</h2><span class="card-sub">${rd.miner.length} note(s) · ${fmtZ0(rd.totalMiner || 0, 8)}</span></div>
      ${rd.miner.length ? `<div class="table-wrap"><table class="tbl"><thead><tr><th>Block</th><th class="num">Amount</th><th class="num">Confs</th><th>Status</th></tr></thead><tbody>${rd.miner.slice(0, 12).map((t) => `<tr><td>${fmtN(t.height)}</td><td class="num ok">+${esc(fmtZ0(t.amount, 8))}</td><td class="num">${fmtN(t.confirmations)}</td><td>${t.matured ? `<span class="chip ok">Mature</span>` : `<span class="chip warn">Immature</span>`}</td></tr>`).join("")}</tbody></table></div>` : `<div class="empty">${icon("hammer")}<b>No mining reward notes</b><span>${ws.unlocked ? "Mining is optional; pool rewards arrive as notes when the pool pays your address." : "Unlock the wallet to load mining rewards."}</span></div>`}
      <div class="rowf mt12"><button class="btn btn-ghost btn-sm" onclick="openTab('mining')">${icon("hammer")}Mining page</button><button class="btn btn-ghost btn-sm" onclick="showRewardsCli()" ${!ws.unlocked || ws.mode !== "full" || ws.busy ? "disabled" : ""}>${icon("terminal")}Run z0-wallet rewards</button></div>
      <div id="rewCli"></div>
    </div>
  </div>`;
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("info")}</div><h2>What pays what</h2></div><div class="rows tight">${krow("Staking rewards", "Minted inside the attestation transaction of each epoch; the daemon claims them automatically; spendable after the reward maturity (" + (rewardMaturity() != null ? fmtN(rewardMaturity()) + " blocks" : "maturity") + ").")}${krow("Mining rewards", "Pool credits in the reward account; claim to turn mature credits into one note.")}${krow("Finality voting", "No separate reward under the current protocol.")}${krow("Reward account claims", "One note per claim request; ordinary note (no reward maturity).")}</div></div>`;
  return html;
}
async function claimRewardsAction() {
  if (!requireUnlockedFor("claim rewards")) return;
  const rew = S.extra.reward || {};
  const ok = await confirmDlg({ title: "Claim rewards", icon: "coins", confirmText: "Claim rewards", body: `Ask the node to turn every mature reward-account credit (<b>${esc(fmtZ0(rew.claimable || 0, 6))}</b>) into one note to this wallet? This is an official claim request held in the node's memory.` });
  if (!ok) return;
  try {
    const r = await withFresh(() => walletRpc("claim_rewards", {}), "claim rewards");
    toast("Claim: " + ((r && r.status) || "requested") + " · claimable " + fmtZ0((r && r.claimable) || 0, 6), r && r.requested ? "ok" : "bad");
    await ensureWallet(true);
    renderView(true);
  } catch (e) {
    toast(e.message, "bad");
  }
}

/* ------------------------------------------------------------------------------------------------
   16. MINING
   ------------------------------------------------------------------------------------------------ */
/* WP3 F004/F005/F035/F088: helpers for the one-shot miner state, the running-vs-saved config
   and the guard wording (shared by the Mining page, Settings -> Mining and the tests). */
function minerIsEnabled(m) {
  // D2 one-shot semantics: "enabled" = run/miner.want exists (status miner.want, read from the
  // live file). Payloads without want fall back to the guard's paused flag.
  return !!(m && (m.want === true || (m.want === undefined && m.paused === true)));
}
/* WP3: the default pool site (https only), a plain constant so template literals never carry a
   bare URL with "//" in them. */
const MINER_DEFAULT_SITE = "https://pool.z0.network";
function minerReasonLabel(r) {
  return r === "not_charging" ? "not charging" : r === "thermal" ? "thermal status limit" : r === "battery_temp" ? "battery temperature limit" : r === "rate_limited" ? "restart rate limit" : r === "not_configured" ? "no reward address" : String(r || "paused");
}
function minerLimit(m, cfg) {
  // WP3 F035: the effective battery-temperature limit (hard ceiling 45 C) the guard applies.
  return m && m.temp_limit_effective != null ? num(m.temp_limit_effective, 45) : Math.min(num(cfg && cfg.temp_limit_c, 40), 45);
}
function minerGuardSummary(m) {
  // Truthful Thermal Protection summary from the service's own guard state: "Not mining" when
  // nothing is enabled/running, "Paused (reason)" only when the service paused an enabled
  // miner, "OK" only while it runs. Missing telemetry is shown as "—", never as 0 C.
  const st = S.status || {};
  const y = st.system || {};
  const cfg = (m && m.config && typeof m.config === "object" ? m.config : null) || {};
  const thermal = numOrNull(y.thermal_status);
  const btemp = numOrNull(y.battery_temp_c);
  const limit = minerLimit(m, cfg);
  const tel = (thermal != null ? "thermal " + thermal : "thermal —") + " · battery " + (btemp != null ? btemp.toFixed(1) + " °C" : "—");
  const enabled = minerIsEnabled(m);
  if (m && m.running) return { v: "OK", s: "mining · " + tel + " (effective limit " + limit + " °C)", tone: "" };
  if (enabled && m.paused === true) {
    const r = m.paused_reason;
    const v = r === "thermal" ? "Paused (thermal)" : r === "battery_temp" ? "Paused (battery)" : r === "not_charging" ? "Paused (not charging)" : r === "rate_limited" ? "Paused (rate limit)" : r === "not_configured" ? "Paused (no reward address)" : "Paused";
    const extra = r === "not_charging" || r === "thermal" || r === "battery_temp" ? " · effective limit " + limit + " °C" : "";
    return { v: v, s: String(m.paused_detail || m.paused_reason || "") + extra, tone: r === "thermal" ? "red" : "amber" };
  }
  if (enabled) return { v: "Waiting to start", s: String(m.paused_detail || m.paused_reason || "waiting for the miner guard / telemetry"), tone: "amber" };
  return { v: "Not mining", s: "miner stopped · " + tel + " (effective limit " + limit + " °C)", tone: "neutral" };
}
function viewMining() {
  const s = S.status || {};
  const m = s.miner || {};
  const cfg = (m.config && typeof m.config === "object" ? m.config : null) || {};
  const active = m.active && typeof m.active === "object" ? m.active : null;
  const configured = !!(cfg && cfg.address);
  const enabled = minerIsEnabled(m);
  const paused = enabled && !m.running && m.paused === true;
  const waiting = enabled && !m.running && m.paused !== true;
  const pending = m.running === true && m.pending_restart === true && !!active;
  const limit = minerLimit(m, cfg);
  const hist = (S.history && S.history.points) || [];
  // WP3 F036: only samples recorded while the miner ran are plotted (no flat line after Stop /
  // a guard pause), and the axis uses the same adaptive H/s-KH/s-MH/s format as the card.
  const hr = hist.filter((p) => p && p.hashrate != null && p.miner === true);
  S.charts["mineHash"] = { kind: "line", spec: { series: [{ points: hr.map((p) => [p.t, p.hashrate]), color: chartColors().em, fill: true }], leftFmt: (v) => fmtHashrate(v), zero: true } };
  const hasHr = hr.length >= 2;
  let html = pageHead("Mining", "Optional pool miner (official z0-miner, QPoW CPU) — disabled by default and independent of the node, staking and voting.", "");
  // WP3 F004 (D2, one-shot mining): enabled = run/miner.want exists; a guard pause is
  // "enabled — paused (<reason>)" and resumes when the condition clears; Stop miner cancels the
  // request (also while the miner is not running) and the miner then never restarts by itself.
  if (paused) {
    html += `<div class="banner warn mb12" data-miner-paused>${icon("alert")}<div class="bn-body"><b>Mining is enabled — paused (${esc(minerReasonLabel(m.paused_reason))}).</b> ${esc(String(m.paused_detail || m.paused_reason || "waiting for the first battery/thermal sample"))} It resumes automatically when the condition clears${m.rate_limited === true ? "; automatic restarts are rate-limited — press Start to retry now" : ""}. Press <b>Stop miner</b> to cancel mining.</div></div>`;
  } else if (waiting) {
    html += `<div class="banner warn mb12" data-miner-paused data-miner-waiting>${icon("alert")}<div class="bn-body"><b>Mining is enabled — waiting to start.</b> ${esc(String(m.paused_detail || m.paused_reason || "starting the miner"))}. Press <b>Stop miner</b> to cancel mining.</div></div>`;
  } else if (!m.running) {
    html += `<div class="banner info mb12">${icon("info")}<div class="bn-body"><b>Mining is stopped.</b> Configure a reward address and press Start. Mining never starts by itself, and a stopped miner stays stopped across charger changes, reboots, app updates and Stop all services.</div></div>`;
  }
  if (pending) {
    html += `<div class="banner warn mb12" data-miner-pending>${icon("refresh")}<div class="bn-body"><b>Saved miner settings are pending — press Restart to apply them.</b> The running miner (pid ${esc(String(m.pid || "?"))}) still uses its current arguments: reward address <span class="mono tiny">${esc(shortAddr(String(active.address || ""), 14, 8))}</span>, pool ${esc(String(active.pool_site || "https://pool.z0.network"))}, rig ${esc(String(active.rig || "rig1"))}, ${esc(String(active.cpu_workers != null ? active.cpu_workers : 1))} configured thread(s). Temperature limit and charging-only changes apply immediately without a restart.</div></div>`;
  }
  const guard = minerGuardSummary(m);
  html += `<div class="stats">
    ${statCard({ icon: "hammer", k: "Miner Process", v: m.running ? "Running" : paused ? "Paused" : waiting ? "Enabled — starting" : "Stopped", s: m.running ? "pid " + esc(String(m.pid || "?")) + (m.uptime_secs != null ? " · " + esc(fmtDur(m.uptime_secs)) : "") + (pending ? " · saved changes pending restart" : "") : paused ? "enabled — paused (" + esc(minerReasonLabel(m.paused_reason)) + ") · " + esc(String(m.paused_detail || "")) : waiting ? "enabled — " + esc(String(m.paused_detail || m.paused_reason || "waiting to start")) : configured ? "configured · not started" : "not configured", tone: m.running ? "" : paused || waiting ? "amber" : "neutral" })}
    ${statCard({ icon: "zap", k: "Hashrate", v: m.hashrate_mh != null ? fmtHashrate(m.hashrate_mh) : "—", s: m.running ? (m.hashrate_mh != null ? "reported by z0-miner (live log, last 60 s)" : "no live report from z0-miner in the last 60 s") : m.shares_sent != null ? "miner stopped · last run only" : "miner stopped", tone: "blue" })}
    ${statCard({ icon: "check-circle", k: "Shares", v: m.shares_ok != null ? fmtN(m.shares_ok) + " accepted" : "—", s: m.shares_sent != null ? fmtN(m.shares_sent) + " sent · " + fmtN(m.shares_bad || 0) + " rejected" + (m.running ? "" : " · last run") : m.running ? "hashing · no share sent yet" : "no share report yet", tone: "violet" })}
    ${statCard({ icon: "box", k: "z0 Blocks Found", v: m.z0_blocks != null ? fmtN(m.z0_blocks) : "—", s: m.z0_blocks != null && !m.running ? "pool report · last run" : "pool report", tone: "amber" })}
    ${statCard({ icon: "thermo", k: "Thermal Protection", v: esc(guard.v), s: esc(guard.s), tone: guard.tone })}
  </div>`;
  const siteSaved = String(cfg.pool_site || "https://pool.z0.network");
  const rigSaved = String(cfg.rig || "rig1");
  const addrSaved = String(cfg.address || "");
  const siteActive = active ? String(active.pool_site || "https://pool.z0.network") : "";
  const rigActive = active ? String(active.rig || "rig1") : "";
  const addrActive = active ? String(active.address || "") : "";
  const workActive = active && active.cpu_workers != null ? Number(active.cpu_workers) : null;
  const pendNote = (saved, cur) => (pending && String(saved) !== String(cur) ? ` <span class="warn">· saved: ${esc(String(saved))} (pending restart)</span>` : "");
  const chartHtml = `<div class="grid g2 mt16">${chartCard("mineHash", "Hashrate History", "zap", "", hasHr, `<b>${m.running ? "Collecting hashrate history" : "No hashrate history"}</b><span>${m.running ? "The chart draws after a few one-minute samples." : "Start the miner to record hashrate samples; the chart appears once at least two samples exist."}</span>`, `<span>${icon("zap", "sm")} Reported hashrate (auto units: H/s · KH/s · MH/s), one sample per minute while the miner runs</span>`, "")}
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("cloud")}</div><h2>Pool &amp; Worker Status</h2></div>
      <div class="rows tight">
        ${krow("Pool site", active ? `${esc(siteActive)}${pendNote(siteSaved, siteActive)}` : (cfg.pool_site ? esc(String(cfg.pool_site)) : `${esc(MINER_DEFAULT_SITE)} <span class="mut">(default)</span>`))}
        ${krow("Worker (rig)", active ? `${esc(rigActive)}${pendNote(rigSaved, rigActive)}` : esc(rigSaved))}
        ${krow("Reward address", active ? `<span class="mono tiny">${esc(shortAddr(addrActive, 14, 8))}</span> <button class="icon-mini" title="Copy" aria-label="Copy" onclick="copyText(this.dataset.v)" data-v="${esc(addrActive)}">${icon("copy")}</button>${pending && addrSaved !== addrActive ? ` <span class="warn">· saved: <span class="mono tiny">${esc(shortAddr(addrSaved, 14, 8))}</span> (pending restart)</span>` : ""}` : cfg.address ? `<span class="mono tiny">${esc(shortAddr(addrSaved, 14, 8))}</span> <button class="icon-mini" title="Copy" aria-label="Copy" onclick="copyText(this.dataset.v)" data-v="${esc(addrSaved)}">${icon("copy")}</button>` : `<span class="warn">not set</span>`)}
        ${krow("CPU workers", `${esc(String(m.effective_workers != null ? m.effective_workers : (cfg.cpu_workers != null ? cfg.cpu_workers : 1)))} thread(s)${m.perf_cap != null ? ` <span class="warn">· capped to ${esc(String(m.perf_cap))} by performance profile ${esc(String(m.perf_profile || ""))}</span> (configured ${esc(String(cfg.cpu_workers != null ? cfg.cpu_workers : 1))})` : ""}${pending && workActive != null && Number(cfg.cpu_workers || 1) !== workActive ? ` <span class="warn">· saved: ${esc(String(cfg.cpu_workers))} (pending restart)</span>` : ""}`)}
        ${krow("Charging only", cfg.charging_only === false ? "no" : "yes")}
        ${krow("Battery temperature limit", `${esc(String(limit))} °C effective (hard ceiling 45 °C)${num(cfg.temp_limit_c, 40) > 45 ? ` — saved ${esc(String(cfg.temp_limit_c))} °C is capped to 45 °C` : ""}`)}
        ${krow("Last share report", m.shares_sent != null ? `${fmtN(m.shares_sent)} sent · ${fmtN(m.shares_ok)} accepted · ${fmtN(m.shares_bad)} rejected${m.running ? "" : " · last run"}` : "—")}
      </div>
      <div class="rowf mt12"><button class="btn btn-primary" onclick="ctl('miner-start','Start the pool miner with the saved configuration?')" ${!configured || m.running ? "disabled" : ""}>${icon("play")}Start miner</button><button class="btn btn-ghost" onclick="ctl('miner-restart','Restart the miner?${pending ? " The pending saved configuration is applied." : ""}')" ${!configured ? "disabled" : ""}>${icon("refresh")}Restart${pending ? " to apply" : ""}</button><button class="btn btn-danger" onclick="ctl('miner-stop','Stop the miner? Mining is disabled and will not restart by itself.', true)" ${!(enabled || m.running) ? "disabled" : ""}>${icon("square")}Stop miner</button></div>
      <div class="note mt8">The app stops the miner while Android thermal status ≥ 3, while the battery is at or above the effective limit (${esc(String(limit))} °C, hard ceiling 45 °C), or (if chosen) while the tablet is not charging. Mining shares the tablet's CPU with the node, voter and dashboard — keep CPU threads low (1–2) so staking and voting stay responsive. The guard is evaluated every 2 s, but battery and thermal telemetry is sampled every 30 s, so a guard can take up to about 30 s to react.</div>
    </div>
  </div>`;
  html += chartHtml;
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("sliders")}</div><h2>Miner Configuration</h2>${pending ? `<span class="sp"></span><span class="chip warn">Saved — pending restart</span>` : ""}</div>
      <div class="field"><label for="mc.addr">Reward address (your wallet's mainnet z01… address — copy it from the Wallet tab; validated before saving)</label><input id="mc.addr" class="input mono" oninput="S.forms['mc.addr']=this.value" value="${esc(String(formOr("mc.addr", cfg.address || "")))}" placeholder="z01…"></div>
      <div class="frow mt12"><div class="field"><label for="mc.site">Pool site (https URL)</label><input id="mc.site" class="input" oninput="S.forms['mc.site']=this.value" value="${esc(String(formOr("mc.site", cfg.pool_site || "https://pool.z0.network")))}"></div><div class="field"><label for="mc.rig">Rig name (worker suffix)</label><input id="mc.rig" class="input" oninput="S.forms['mc.rig']=this.value" value="${esc(String(formOr("mc.rig", cfg.rig || "rig1")))}"></div></div>
      <div class="frow3 mt12"><div class="field"><label for="mc.workers">CPU threads (1–64; the Performance profile can cap them)</label><input id="mc.workers" class="input" inputmode="numeric" oninput="S.forms['mc.workers']=this.value" value="${esc(String(formOr("mc.workers", cfg.cpu_workers != null ? String(cfg.cpu_workers) : "1")))}"></div><div class="field"><label for="mc.temp">Pause above battery temp (°C, 30–45; hard ceiling 45 °C)</label><input id="mc.temp" class="input" inputmode="numeric" oninput="S.forms['mc.temp']=this.value" value="${esc(String(formOr("mc.temp", cfg.temp_limit_c != null ? String(cfg.temp_limit_c) : "40")))}"></div><div class="field"><label>Charging only</label><label class="check" style="min-height:42px"><input type="checkbox" ${formOr("mc.charge", cfg.charging_only !== false) ? "checked" : ""} onchange="S.forms['mc.charge']=this.checked"> mine only while charging</label></div></div>
      <div class="rowf mt12"><button class="btn btn-primary" onclick="saveMinerCfg()">${icon("check")}Save configuration</button></div>
      <div class="note mt8">Saving writes <code>run/miner.json</code>; the miner is not started automatically. ${pending ? "The running miner keeps its current arguments until you press Restart: reward address, pool site, rig and CPU threads need a restart; temperature limit and charging-only apply live." : "Reward address, pool site, rig and CPU threads are validated as z0-miner expects (an all-upper reward address from the Receive QR is accepted and saved in lower case); the pool site must be an https address — plain http would send the pool configuration and your reward address in clear text)."}</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic amber">${icon("coins")}</div><h2>Mining Rewards</h2></div>
      <div class="rows tight">${krow("Reward account", S.extra.reward ? (S.extra.reward.registered ? `<span class="ok">registered</span>` : `<span class="warn">not registered</span>`) : "unlock the wallet to load")}${krow("Claimable now", S.extra.reward ? fmtZ0(S.extra.reward.claimable || 0, 8) : "—")}${krow("Total credits", S.extra.reward ? fmtZ0(S.extra.reward.total || 0, 8) : "—")}</div>
      <div class="rowf mt12"><button class="btn btn-soft" onclick="openTab('rewards')">${icon("gift")}Open Rewards</button></div>
      <div class="note mt8">The official <code>z0-miner</code> registers your reward address with the pool; the pool pays confirmed blocks to that address as credits in the node's reward account. <b>Solo mining is not supported on Android</b> (the official solo setup needs the Linux-only <code>z0-poold</code>).</div>
    </div>
  </div>`;
  return html;
}
async function saveMinerCfg() {
  try {
    // WP3 F005/F033: untouched fields keep the SAVED configuration (not an empty string): the
    // form prefills the saved run/miner.json, so saving after editing only one field must send
    // the saved reward address / pool / rig / limit for the ones the owner did not touch.
    const c0 = ((S.status && S.status.miner && S.status.miner.config && typeof S.status.miner.config === "object") ? S.status.miner.config : null) || {};
    const val = (k, d) => String(S.forms[k] !== undefined ? S.forms[k] : formOr(k, d)).trim();
    const cfg = {
      address: val("mc.addr", c0.address || ""),
      pool_site: val("mc.site", c0.pool_site || "https://pool.z0.network"),
      rig: val("mc.rig", c0.rig || "rig1"),
      cpu_workers: parseInt(S.forms["mc.workers"] !== undefined ? S.forms["mc.workers"] : (c0.cpu_workers != null ? String(c0.cpu_workers) : "1"), 10) || 1,
      temp_limit_c: parseInt(S.forms["mc.temp"] !== undefined ? S.forms["mc.temp"] : (c0.temp_limit_c != null ? String(c0.temp_limit_c) : "40"), 10) || 40,
      charging_only: S.forms["mc.charge"] !== undefined ? !!S.forms["mc.charge"] : c0.charging_only !== false,
    };
    const r = await postJ("/api/miner/config", cfg);
    S.extra.minerCfg = r.config || cfg;
    ["mc.addr", "mc.site", "mc.rig", "mc.workers", "mc.temp", "mc.charge"].forEach((k) => delete S.forms[k]);
    await refreshStatus(true);
    // WP3 F005: saving while the miner runs never restarts it silently; the new argv fields
    // stay pending until the owner presses Restart. Live fields apply immediately.
    const st = (S.status && S.status.miner) || {};
    if (st.running === true && st.pending_restart === true) toast("Miner configuration saved — press Restart on the Mining page to apply the new reward address / pool site / rig / CPU threads (temperature limit and charging-only apply immediately)", "ok", 5600);
    else toast("Miner configuration saved", "ok");
    renderView(true);
  } catch (e) {
    toast(e.message, "bad");
  }
}


/* ------------------------------------------------------------------------------------------------
   17. NODE & STORAGE
   ------------------------------------------------------------------------------------------------ */
function viewNode() {
  const sub = S.sub.node || "node";
  const s = S.status || {};
  const st = s.storage || {};
  const tabs = [["node", "Node", "server"], ["storage", "Storage", "drive"], ["pruning", "Pruning", "scissors"], ["updates", "Updates", "download"]];
  // note: icon "scissors" does not exist; use "filter"
  tabs[2][2] = "filter";
  let body = "";
  if (sub === "storage") body = nodeStorage();
  else if (sub === "pruning") body = nodePruning();
  else if (sub === "updates") body = nodeUpdates();
  else body = nodePanel();
  return pageHead("Node & Storage", "Synchronization, network health, Gabara Storage Saver, chain database size and app updates.", "") + subtabsHtml(tabs, sub) + migrationBannerHtml(s) + replayBannerHtml(s) + body;
}
function nodePanel() {
  const s = S.status || {};
  const n = s.node || {};
  const v = s.voter || {};
  const y = s.system || {};
  const est = y.storage_est || {};
  const peers = n.peers || {};
  // WP2 C1 (D1): the node panel uses the one sync state (600 s tip-age rule, outbound peers,
  // 900 s height-progress stall); a stalled tip older than 600 s is "catching up", not stalled.
  const syncSt = nodeSyncState(s);
  const tipAge = numOrNull(n.tip_age_secs);
  const laneAge = numOrNull(n.tip_lane_age_secs);
  const tipStalled = typeof n.stalled === "boolean" ? n.stalled : null;
  const hu = numOrNull(n.height_unchanged_secs);
  const epochs = S.node.stake ? S.node.stake.epoch_blocks : null;
  const restarts = numOrNull(y.restarts_z0d);
  const netUp = y.network_up;
  const healthTone = !n.running ? "red" : !n.rpc_ok ? "amber" : syncSt === "synced" ? "" : "amber";
  let html = `<div class="stats">
    ${statCard({ icon: "server", k: "Node", v: n.running ? (n.rpc_ok ? "Running" : "Starting…") : "Stopped", s: n.running ? "pid " + (n.pid || "?") + " · " + fmtDur(n.uptime_secs) : "not running", tone: healthTone })}
    ${statCard({ icon: "layers", k: "Chain Height", v: fmtN(n.height), s: "finalized " + fmtN(n.finalized_height) + " · epoch " + (n.epoch != null ? n.epoch : "—"), tone: "blue" })}
    ${statCard({ icon: "wifi", k: "Connected Peers", v: peers.count != null ? String(peers.count) : "—", s: peers.count != null ? "in " + (peers.inbound || 0) + " · out " + (peers.outbound || 0) : "no peer data", tone: peers.count ? "" : "amber" })}
    ${statCard({ icon: "clock", k: "Node Uptime", v: fmtDur(n.uptime_secs), s: restarts != null ? restarts + " watchdog restart(s) since service start" : "watchdog restarts n/a", tone: "violet" })}
  </div>`;
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("server")}</div><h2>Synchronization</h2><span class="sp"></span><span class="chip ${syncSt === "synced" ? "ok" : syncSt === "offline" ? "bad" : "warn"}">${syncSt === "synced" ? icon("check") + syncLabel(syncSt) : esc(syncLabel(syncSt, numOrNull(s.core_replay_percent)))}</span></div>
      <div class="rows tight">
        ${krow("Current height (local tip)", fmtN(n.height))}
        ${krow("Network height", syncSt === "synced" ? `${fmtN(n.height)} <span class="mut">· local tip ${fmtDur(tipAge)} old</span>` : (syncSt === "offline" || syncSt === "starting") ? "—" : `<span class="warn">unconfirmed (local tip ${tipAge != null ? fmtDur(tipAge) + " old" : "age unknown"})</span>`)}
        ${krow("Finalized height", fmtN(n.finalized_height), "mut")}
        ${krow("Connected peers", peers.count != null ? `${peers.count} (in ${peers.inbound || 0} / out ${peers.outbound || 0})` : "—")}
        ${krow("Last block age", tipAge != null ? fmtDur(tipAge) : "—", tipAge != null && tipAge <= 600 ? "ok" : "")}
        ${krow("Freshest tip lane age", laneAge != null ? fmtDur(laneAge) : "—")}
        ${krow("Tip older than expected", tipStalled === true ? `<span class="warn">yes — lanes late or finality conflict</span>` : tipStalled === false ? `<span class="ok">no</span>` : `<span class="mut">unknown (stall report unavailable)</span>`)}
        ${krow("Height progress", hu == null ? `<span class="mut">not reported</span>` : n.progress_stalled === true ? `<span class="bad">no new block height for ${fmtDur(hu)}</span>` : `<span class="${hu >= 600 ? "warn" : "ok"}">last change ${fmtDur(hu)} ago (no-progress stall at 15m)</span>`)}
        ${krow("Stall report detail", (Array.isArray(n.stall_reasons) && n.stall_reasons.length && syncSt !== "synced") ? esc(n.stall_reasons.slice(0, 4).join(" · ")) : "—")}
        ${krow("Mempool", n.mempool != null ? fmtN(n.mempool) + " tx" : "—")}
        ${krow("Epoch", n.epoch != null ? `${n.epoch} → next ${n.epoch + 1}${epochs ? " (" + fmtN(epochs) + " blocks)" : ""}` : "—")}
        ${krow("Eligible stake weight", n.eligible_weight_atoms != null ? fmtZ0(n.eligible_weight_atoms, 2) : "—")}
        ${krow("Node version / network", `${esc(String(n.version || "—"))} · ${esc(String(n.network || "—"))}`)}
        ${krow("Voter", v.running ? (v.stopping === true ? `<span class="warn">stopping — the node is down</span>` : `<span class="ok">running · pid ${esc(String(v.pid || ""))} · ${fmtDur(v.uptime_secs)}</span>`) : `<span class="bad">not running</span>`)}
        ${krow("Network interface (app telemetry)", netUp === true ? `<span class="ok">up</span>` : netUp === false ? `<span class="bad">down</span>` : `<span class="mut">not reported</span>`)}
        ${krow("Watchdog restarts (z0d, since service start)", restarts != null ? String(restarts) : `<span class="mut">not reported</span>`)}
        ${krow("Keeper watchdog", keeperStateHtml(s.keeper_alive) + (s.keeper_heartbeat_age_secs != null ? ` <span class="mut">· ${fmtDur(s.keeper_heartbeat_age_secs)} ago</span>` : ""))}
      </div>
      <div class="note mt8">The local node does not expose peer-reported chain heights over RPC; the sync state uses the node's own tip age (getstallreport), outbound peers and the height-progress clock (height unchanged for 15 minutes = stalled). Finalized height stays 0 while network finality is inactive.</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic">${icon("power")}</div><h2>Node Controls</h2></div>
      <div class="note">The node (z0d) and voter run as a foreground service with a watchdog. These controls restart only z0d and its voter; the wallet, staking daemon and miner are separate processes.</div>
      <div class="rowf mt12"><button class="btn btn-primary" onclick="ctl('start')" ${n.running ? "disabled" : ""}>${icon("play")}Start node</button><button class="btn btn-ghost" onclick="ctl('restart','Restart the node and voter?')">${icon("refresh")}Restart</button><button class="btn btn-danger" onclick="ctl('stop','Stop the node and voter? Wallet and staking daemon are separate.', true)" ${!n.running ? "disabled" : ""}>${icon("square")}Stop node</button></div>
      <div class="rows tight mt12">
        ${krow("App build", esc(String(s.app_version || "—")))}
        ${krow("Embedded core (z0d)", esc(String(s.core_version || "—")) + (s.core_running_version ? " · running " + esc(String(s.core_running_version)) : ""))}
        ${krow("Upstream z0", esc(String(s.upstream_z0_version || "—")))}
        ${krow("Dashboard uptime", fmtDur(y.dashboard_uptime_secs))}
        ${krow("Device uptime", fmtDur(y.uptime_secs))}
        ${krow("IP (wlan0)", y.ip || `<span class="mut">not reported on this platform</span>`)}
      </div>
      <div class="note mt8">More service controls are in <button class="link-btn" onclick="openTab('system','services')">System → Services</button>.</div>
    </div>
  </div>`;
  return html;
}
function storageStats(st, y) {
  const est = y.storage_est || {};
  const totalB = num(y.storage_total_kb) != null ? num(y.storage_total_kb) * 1024 : null;
  const usedB = num(y.storage_used_kb) != null ? num(y.storage_used_kb) * 1024 : null;
  const availB = num(y.storage_avail_kb) != null ? num(y.storage_avail_kb) * 1024 : null;
  const syncPhase = storageSyncPhase(st, y);
  const physMeasured = est.forecast_state === "estimate" && est.physical_mb_per_day != null;
  return {
    est,
    syncPhase,
    totalB,
    usedB,
    availB,
    usedPct: usedB != null && totalB ? clamp((usedB / totalB) * 100, 0, 100) : null,
    // rc11: primary estimates come from physical (allocated) measurements only; there is no
    // hardcoded fallback rate and no logical/model figure is presented as measured.
    physMeasured,
    growthB: physMeasured ? est.physical_mb_per_day * 1048576 : null,
    daysLeft: physMeasured && est.days_to_stop_physical != null ? est.days_to_stop_physical : null,
    fullAt: physMeasured && est.physical_stop_at != null ? est.physical_stop_at : null,
    daysToStop: physMeasured ? est.days_to_stop_physical : null,
    stopAt: physMeasured ? est.physical_stop_at : null,
    // legacy logical fields kept for secondary/compatibility displays only
    logicalGrowthB: st.growth_mb_per_day != null ? st.growth_mb_per_day * 1048576 : null,
    logicalDaysLeft: est.days_left != null ? est.days_left : st.days_left,
    logicalDaysToStop: est.days_to_stop,
    logicalStopAt: est.stop_at,
    warnTier: est.warn_tier || "",
    lowStop: !!est.low_storage_stop,
    stopThresholdB: est.stop_threshold_mb != null ? est.stop_threshold_mb * 1048576 : null,
    // Version-2 allocated accounting (NodeService StoragePolicy/StorageScan): physical growth
    // from st_blocks, its own forecast state, and the data directory's allocated/logical/available bytes.
    physGrowthB: est.physical_mb_per_day != null ? est.physical_mb_per_day * 1048576 : null,
    physDaysStop: est.days_to_stop_physical != null ? est.days_to_stop_physical : null,
    physStopAt: est.physical_stop_at,
    physWindow: est.physical_window_min,
    physSamples: est.physical_samples,
    forecastState: est.forecast_state || "",
    allocMB: est.allocated_mb,
    logicalMB: est.logical_mb != null ? est.logical_mb : est.data_mb,
    availMB: est.available_mb,
    allocSrc: est.alloc_src || "",
    tempWrite: !!est.temporary_write,
  };
}
// Plain-language state of the allocated (physical) forecast; a number is only shown when the
// service measured a steady allocated trend from stable samples (StoragePolicy).
function physStateLabel(z) {
  const s = z.forecastState;
  if (s === "estimate") return "measured allocated trend";
  if (s === "insufficient") return "collecting samples — 3 stable samples over 20 min needed";
  if (s === "stale") return "stale — no recent allocation sample";
  if (s === "temporary write") return "checkpoint write in progress — sample unstable";
  if (s === "variable") return "growth varies too much for a countdown";
  if (s === "flat or shrinking") return "not growing";
  if (s === "unavailable") return "allocation reading unavailable";
  return "not reported";
}
// ---- RC9 storage optimisation display helpers (pruning, bounded statements cache, growth, lifespan) ----
function mbToBytes(v) {
  return v != null && isFinite(Number(v)) ? Number(v) * 1048576 : null;
}
function growthSourceLabel(src) {
  if (src === "measured_logical") return "measured logical (blocks.z0)";
  if (src === "measured_physical") return "measured physical (allocated)";
  if (src === "model_whole_blocks") return "model: recent whole blocks";
  if (src === "model_digest") return "model: digest form + statements index";
  if (src === "model_digest_all") return "model: stored digest records (older cohort) + statements index";
  if (src === "model_optimised") return "model: optimised growth";
  return src ? String(src) : "unavailable";
}
function lifespanSourceLabel(src) {
  if (src === "measured_physical") return "measured physical growth";
  if (src === "measured_logical") return "measured logical growth";
  if (src === "model_optimised") return "model: optimised growth";
  return src ? String(src) : "unavailable";
}
const STORAGE_SAVER_NAME = "Gabara Storage Saver";
// rc11 — the five displayed Storage Saver states (coloured dot + label) and the profile that
// fresh installations activate automatically after their first full sync.
const SAVER_STATES = {
  active: { dot: "🟢", label: "Active", tone: "ok" },
  waiting: { dot: "🔵", label: "Waiting for initial sync", tone: "info" },
  pending: { dot: "🟡", label: "Activation pending", tone: "warn" },
  disabled: { dot: "⚪", label: "Disabled", tone: "neutral" },
  error: { dot: "🔴", label: "Error", tone: "bad" },
};
const SAVER_PROFILE = { prune_depth: 20160, prune_without_finality: true, statements_cache_mb: 256 };
function saverMeta(state) {
  return SAVER_STATES[state] || SAVER_STATES.disabled;
}
// Chain synchronisation phase reported by the dashboard (storage.sync_phase in /api/status):
// "synced" (the D1 state is synced), "syncing" (initial sync / catch-up / stalled / replay) or
// "offline" (node stopped or RPC unavailable). Storage estimates are only calculated once synced.
function storageSyncPhase(st, y) {
  // WP2 C1 (D1): a replay of the stored blocks is a synchronisation phase even though no RPC
  // answers yet: estimates stay "Calculating after synchronisation".
  if (nodeSyncState(S.status || {}) === "replaying" || (S.status && S.status.core_replay_active === true)) return "syncing";
  const ph = st && st.sync_phase;
  if (ph === "synced" || ph === "syncing" || ph === "offline") return ph;
  return nodeSyncState(S.status || {}) === "offline" ? "offline" : ((S.status && S.status.node && S.status.node.running) ? "syncing" : "offline");
}
// ---- v3.2.0 Storage Saver forecast presentation (formatting only; the model is in main.rs) ----
// The server computes storage.forecast (phase, cutoff/eligibility, fill plan, reserve-first
// warning, post-fill rate, time to the stop reserve, constant-rate scenario, summary). The UI
// never does rate arithmetic: it formats these fields. The old linear "days to reserve" is no
// longer a headline anywhere; it only appears as the labelled constant-rate scenario.
function fcOf(st) {
  return st && st.forecast && typeof st.forecast === "object" ? st.forecast : null;
}
// Days text for a forecast duration: under a day in words, otherwise ~X days (2 decimals < 10).
function fcDays(d) {
  const v = numOrNull(d);
  if (v == null || v < 0) return "Unknown";
  if (v === 0) return "Reserve reached";
  if (v < 1) return "Less than a day";
  return "~" + Number(v).toFixed(v >= 10 ? 1 : 2) + " days";
}
function fcDays2(d) {
  const v = numOrNull(d);
  if (v == null || v < 0) return "unknown";
  if (v === 0) return "0";
  if (v >= 10) return Number(v).toFixed(1);
  return Number(v).toFixed(2);
}
// Growth text: a tiny measured rate keeps the estimate state and says "Below 1 MB/day".
function fcRate(bytes) {
  const b = numOrNull(bytes);
  if (b == null || b < 0) return "Unknown";
  if (b < 1048576) return "Below 1 MB/day";
  return fmtBytes(b) + "/day";
}
const FC_PHASE_META = {
  off: { tone: "neutral", dot: "⚪" },
  paused_blocked: { tone: "bad", dot: "🔴" },
  insufficient_data: { tone: "warn", dot: "🟡" },
  saver_enabled: { tone: "info", dot: "🔵" },
  filling: { tone: "info", dot: "🔵" },
  eligible: { tone: "warn", dot: "🟡" },
  reclaiming: { tone: "ok", dot: "🟢" },
  steady_growth: { tone: "ok", dot: "🟢" },
};
function fcMeta(phase) {
  return FC_PHASE_META[phase] || { tone: "neutral", dot: "⚪" };
}
function fcChipCls(tone) {
  return tone === "ok" ? "ok" : tone === "bad" ? "bad" : tone === "warn" ? "warn" : tone === "info" ? "blue" : "neutral";
}
const FC_BASIS = { depth: "prune depth", reorg_base: "reorganisation horizon bound", checkpoint_cap: "assume-valid checkpoint cap", none: "unknown" };
const FC_TIME_BASIS = {
  reserve_first: "reserve reached first at the current measured rate",
  measured_post_fill: "measured post-fill rate",
  fill_then_measured_post_fill: "fill, then measured post-fill rate",
  none: "post-fill rate unknown",
};
// App-wide measured allocated growth (StoragePolicy, data directory). Used by the Storage Saver
// card, the Overview legend and the device views; a forecast-first formatter with a legacy
// fallback for payloads without storage.forecast.
function saverGrowthPhysical(st, est, syncPhase) {
  const fc = fcOf(st);
  if (syncPhase === "syncing" && !fc) return { tone: "info", text: "Calculating after synchronisation", sub: "measured allocated growth appears after the initial sync" };
  if (syncPhase === "offline" && !fc) return { tone: "warn", text: "Waiting for node", sub: "storage growth is measured once the node is running and synced" };
  if (fc) {
    if (["syncing", "node_unavailable", "no_chain_tip"].indexOf(String(fc.reason || "")) >= 0 && (fc.phase === "insufficient_data" || fc.phase === "paused_blocked")) {
      return { tone: "info", text: "Calculating after synchronisation", sub: "storage growth is measured once the node is running and synced" };
    }
    if (fc.phase === "paused_blocked" && ["replaying", "node_paused", "pending_restart"].indexOf(String(fc.reason || "")) >= 0) {
      return { tone: "info", text: "Calculating after synchronisation", sub: "storage growth is measured once the node is running and synced" };
    }
    const aw = fc.app_wide || {};
    const state = String(aw.forecast_state || "");
    const b = numOrNull(aw.physical_bytes_per_day);
    if (state === "estimate" && b != null) {
      const tiny = b < 1048576;
      return { tone: "ok", text: tiny ? "Below 1 MB/day" : fmtBytes(b) + "/day", sub: "measured allocated growth (app-wide)" + (numOrNull(aw.window_min) != null ? " · " + aw.window_min + " min window" : "") };
    }
    if (state === "variable") return { tone: "warn", text: "Growth varies", sub: "allocation trend too variable for a daily rate" };
    if (state === "flat or shrinking") return { tone: "ok", text: "Not growing", sub: "allocated data size flat or shrinking" };
    if (state === "unavailable") return { tone: "warn", text: "Unavailable", sub: "allocation reading unavailable" };
    if (state === "stale") return { tone: "warn", text: "Collecting samples", sub: "no recent allocation sample (stale telemetry)" };
    if (state === "temporary write") return { tone: "warn", text: "Collecting samples", sub: "checkpoint write in progress — sample unstable" };
    if (state === "insufficient") return { tone: "warn", text: "Collecting samples", sub: "3 stable samples over 20 min needed" };
    return { tone: "warn", text: "Unknown", sub: "app telemetry not reported or stale — no app-wide rate" };
  }
  const state = String(st.growth_measured_physical_state || (est && est.forecast_state) || "");
  const val = mbToBytes(st.growth_measured_physical_mb_per_day);
  const win = num(est && est.physical_window_min) || num(st.growth_window_min);
  // F076: tiny measured rates keep the estimate state and say "Below 1 MB/day" instead of
  // rounding to 0 or falling through to "Collecting samples".
  if (state === "estimate" && val != null) {
    const tiny = val < 1048576;
    return { tone: "ok", text: tiny ? "Below 1 MB/day" : fmtBytes(val) + "/day", sub: "measured physical (allocated) growth" + (win ? " · " + win + " min window" : "") };
  }
  if (state === "variable") return { tone: "warn", text: "Growth varies", sub: "allocation trend too variable for a daily rate" };
  if (state === "flat or shrinking") return { tone: "ok", text: "Not growing", sub: "allocated data size flat or shrinking" };
  if (state === "unavailable") return { tone: "warn", text: "Unavailable", sub: "allocation reading unavailable" };
  if (state === "stale") return { tone: "warn", text: "Collecting samples", sub: "no recent allocation sample" };
  if (state === "temporary write") return { tone: "warn", text: "Collecting samples", sub: "checkpoint write in progress — sample unstable" };
  return { tone: "warn", text: "Collecting samples", sub: "3 stable samples over 20 min needed" };
}
// One formatted view of storage.forecast: tiles, warnings, scenario and details text. Returns
// null when the payload has no forecast object (older backend) — the caller then shows the
// legacy explanation with an "unavailable" note instead of inventing numbers.
function saverForecastView(st, s) {
  const fc = fcOf(st);
  if (!fc) return null;
  const phase = String(fc.phase || "");
  const reason = String(fc.reason || "");
  const meta = fcMeta(phase);
  const label = String(fc.phase_label || phase || "Unknown");
  const freeB = numOrNull(fc.free_bytes);
  const reserveB = numOrNull(fc.reserve_bytes);
  const reserveS = reserveB != null ? fmtBytes(reserveB) : "—";
  const fill = fc.fill || {};
  const tt = fc.time_to_reserve || {};
  const sc = fc.scenario || {};
  const pf = fc.post_fill || {};
  const aw = fc.app_wide || {};
  const pr = fc.prune || {};
  const rg = fc.reorg || {};
  const ck = fc.checkpoint || {};
  const pol = fc.policy || {};
  const firstWhole = numOrNull(fc.first_whole_height);
  const cutoff = numOrNull(fc.cutoff);
  const eligH = numOrNull(fc.eligibility_height);
  const eligB = numOrNull(fc.eligibility_blocks);
  const eligDays = numOrNull(fc.eligibility_eta_days);
  const days = numOrNull(tt.days);
  const lowD = numOrNull(tt.low_days);
  const highD = numOrNull(tt.high_days);
  const projFree = numOrNull(fc.projected_free_bytes);
  const rf = numOrNull(fc.reserve_first_time_days);
  const activePhases = ["filling", "eligible", "reclaiming", "steady_growth"];

  // ---- time to the configured stop reserve (headline; never the linear fill rate)
  let timeText = "Not estimable yet";
  let timeSub = FC_TIME_BASIS[tt.basis || "none"] || "post-fill rate unknown";
  let timeTone = "neutral";
  if (phase === "off" || phase === "paused_blocked" || phase === "insufficient_data" || phase === "saver_enabled") {
    timeText = "No forecast";
    timeSub = phase === "off" ? "archive mode keeps every proof" : "no retention forecast while " + label.toLowerCase();
  } else if (fc.reserve_first) {
    timeText = rf != null ? fcDays(rf) : "Time unknown";
    timeSub = rf != null ? "stop reserve reached before the retention window fills — at the current measured rate" : "stop reserve reached before the retention window fills — no measured allocation rate";
    timeTone = "warn";
  } else if (tt.state === "estimate" && days != null) {
    timeText = fcDays(days);
    timeTone = "ok";
    if (tt.basis === "fill_then_measured_post_fill") {
      timeSub = "fill ≈" + fcDays2(eligDays) + " days, then measured post-fill rate " + fcRate(pf.measured_bytes_per_day);
    } else if (tt.basis === "measured_post_fill") {
      timeSub = "measured post-fill rate " + fcRate(pf.measured_bytes_per_day) + (lowD != null && highD != null ? " · range " + fcDays(lowD) + "–" + fcDays(highD) + " at the measured rate quartiles" : " · uncertainty not quantified");
    } else {
      timeSub = FC_TIME_BASIS[tt.basis || "none"] || "";
    }
  } else if (phase === "steady_growth") {
    timeText = pf.rate_state === "measured" ? "Not estimable yet" : "No countdown";
    timeSub = pf.rate_state === "measured" ? "post-fill rate measured but not positive" : "post-fill growth is " + (String(pf.measured_state || "") === "variable" ? "variable (no countdown)" : "flat or shrinking");
  } else if (phase === "filling") {
    const bits = ["post-fill rate unknown"];
    if (eligDays != null) bits.push("fills in ≈" + fcDays2(eligDays) + " days");
    if (projFree != null) bits.push("≈" + fmtBytes(projFree) + " free when full");
    if (sc.applicable && numOrNull(sc.days) != null) bits.push("constant-rate scenario ~" + fcDays2(sc.days) + " days (not a forecast)");
    timeSub = bits.join(" · ");
    timeTone = "info";
  } else if (phase === "eligible") {
    timeSub = "fill complete — post-fill growth not measured yet";
    timeTone = "info";
  } else if (phase === "reclaiming") {
    timeSub = "growth measurement paused while prune passes settle";
    timeTone = "info";
  }

  // ---- retention phase tile
  let phaseSub = "";
  if (activePhases.indexOf(phase) >= 0) {
    phaseSub = "cutoff " + (cutoff != null ? fmtN(cutoff) : "unknown") + " (" + (FC_BASIS[fc.cutoff_basis] || "unknown") + ") · oldest full proof " + (firstWhole != null ? fmtN(firstWhole) : "unknown");
  } else if (phase === "off") {
    phaseSub = "archive mode";
  } else {
    phaseSub = reason ? String(reason).replace(/_/g, " ") : "";
  }

  // ---- eligibility tile
  let eligText = "Unknown";
  let eligSub = reason ? String(reason).replace(/_/g, " ") : "no eligibility data";
  if (phase === "filling" && eligH != null) {
    eligText = "Eligible at tip " + fmtN(eligH);
    eligSub = "oldest full proof " + fmtN(firstWhole) + " + " + fmtN(pol.lag_blocks) + " blocks · ≈" + fmtN(eligB) + " blocks · " + (eligDays != null ? "≈" + fcDays2(eligDays) + " days" : "time unknown");
  } else if (phase === "eligible") {
    if (cutoff != null && firstWhole != null && cutoff >= firstWhole) {
      eligText = "Eligible now (≤ " + fmtN(cutoff) + ")";
      eligSub = "oldest full proof " + fmtN(firstWhole) + " · " + (reason === "awaiting_pass" ? "z0d runs a prune pass every 10 minutes" : "last pass reported nothing new");
    } else {
      eligText = eligH != null ? "Next eligible at tip " + fmtN(eligH) : "Unknown";
      eligSub = "oldest retained full proof " + (firstWhole != null ? fmtN(firstWhole) : "unknown") + (eligB != null ? " · ≈" + fmtN(eligB) + " blocks" : "") + (eligDays != null ? " · ≈" + fcDays2(eligDays) + " days" : "");
    }
  } else if (phase === "reclaiming" || phase === "steady_growth") {
    eligText = cutoff != null ? "Eligible ≤ " + fmtN(cutoff) : "Unknown";
    eligSub = "oldest full proof " + (firstWhole != null ? fmtN(firstWhole) : "unknown") + " · " + (FC_BASIS[fc.cutoff_basis] || "unknown");
  } else if (phase === "paused_blocked" && reason === "checkpoint_bound") {
    eligSub = "every stored full proof is above the assume-valid checkpoint " + (ck.bundled_height != null ? fmtN(ck.bundled_height) : "unknown") + " — nothing prunable in this profile";
  }

  // ---- additional fill tile
  let fillText = "—";
  let fillSub = "only while the retention window fills";
  if (phase === "filling") {
    if (numOrNull(fill.bytes) != null) {
      fillText = "≈" + fmtBytes(fill.bytes);
      if (fill.source === "measured_rate") fillSub = "measured allocated rate" + (numOrNull(fill.window_min) ? " · " + fill.window_min + " min window" : "");
      else if (fill.source === "whole_record_model") fillSub = "projection: recent whole-record mean" + (numOrNull(fill.whole_record_mean_bytes) != null ? " (" + fmtBytes(fill.whole_record_mean_bytes) + "/block)" : "") + " — projection, not measured";
      else fillSub = "source unknown";
      if (fill.model_disagrees === true) fillSub += " · whole-record cross-check differs by more than 35 %";
    } else {
      fillText = "Unknown";
      fillSub = "no measured allocated rate and no whole-record mean — no number invented";
    }
  }

  // ---- free space now → at fill end
  let freeText = freeB != null ? fmtBytes(freeB) : "Unknown";
  if (projFree != null) freeText += " → ≈" + fmtBytes(projFree);
  let freeSub = "stop reserve " + reserveS + " (configured)";
  if (projFree != null) {
    const above = numOrNull(fc.projected_free_above_reserve_bytes);
    freeSub += " · " + (above != null && above < 0 ? "below reserve by " + fmtBytes(-above) : "above reserve by " + fmtBytes(above != null ? above : 0));
  }
  if (phase === "filling" && numOrNull(fill.bytes) == null) freeSub += " · additional fill unknown";

  // ---- app-wide measured allocated growth tile
  const pg = saverGrowthPhysical(st, null, "synced");
  let growthSub = pg.sub;
  if (phase === "filling" && String(aw.forecast_state || "") === "estimate") growthSub += " · fill-phase rate (not post-fill)";
  if (numOrNull(aw.rate_low_mib_per_day) != null && numOrNull(aw.rate_high_mib_per_day) != null) {
    growthSub += " · range " + fcRate(aw.rate_low_mib_per_day * 1048576) + "–" + fcRate(aw.rate_high_mib_per_day * 1048576);
  }

  // ---- post-fill growth tile
  let pfText = "Unknown";
  let pfSub = "not measured yet — needs a post-fill window (3 stable samples over 20 min) after the window is full and a reclaim pass";
  let pfTone = "neutral";
  if (pf.rate_state === "measured") {
    if (String(pf.measured_state || "") === "flat or shrinking") {
      pfText = "Not growing";
      pfSub = "measured, post-fill · allocated size flat or shrinking";
    } else if (String(pf.measured_state || "") === "variable") {
      pfText = "Growth varies";
      pfSub = "measured, post-fill · trend too variable for a countdown";
    } else {
      pfText = fcRate(pf.measured_bytes_per_day);
      pfSub = "measured, post-fill · " + (numOrNull(pf.measured_window_min) || 0) + " min window · " + (numOrNull(pf.measured_samples) || 0) + " samples";
      if (numOrNull(pf.measured_low_bytes_per_day) != null && numOrNull(pf.measured_high_bytes_per_day) != null) {
        pfSub += " · range " + fcRate(pf.measured_low_bytes_per_day) + "–" + fcRate(pf.measured_high_bytes_per_day);
      } else {
        pfSub += " · uncertainty not quantified";
      }
      pfTone = "ok";
    }
  } else if (pf.rate_state === "projection") {
    pfText = "≈" + fmtBytes(pf.model_bytes_per_day) + "/day";
    const capNote = pf.cache_capped ? "statements capped: 0 extra growth" : (pf.model_source === "all_digest" ? "older cohort · unbounded statements index" : "unbounded statements index");
    pfSub = "model projection (digest records · " + capNote + ") — projection, not measured";
    if (numOrNull(pf.reduction_pct_projection) != null) pfSub += " · ≈" + Number(pf.reduction_pct_projection).toFixed(1) + " % below the current fill rate (projection, not measured)";
  }

  // ---- chain-only file tile
  const chainAllocB = numOrNull(st && st.chain_allocated_bytes);
  const chainLogB = numOrNull(st && st.chain_logical_bytes);
  const chainText = chainAllocB != null ? fmtBytes(chainAllocB) + " allocated" : (chainLogB != null ? fmtBytes(chainLogB) + " logical" : "Unknown");
  const chainSub = "logical " + fmtBytes(chainLogB != null ? chainLogB : 0) + " · punched " + fmtBytes(numOrNull(st && st.reclaimed_bytes) || 0) + " · chain file only (blocks.z0), separate from the app-wide figure";

  // ---- prune passes reported tile
  const reported = numOrNull(pr.reported_bytes) || 0;
  const pruneText = fmtBytes(reported) + (pr.zero_normal === true ? " (normal while filling)" : "");
  let pruneSub = String(pr.zero_text || "0 B reported in the current log tail") + " · separate figure, never added to punched bytes";
  if (numOrNull(pr.last_success_blocks) != null) {
    pruneSub += " · last pass: " + fmtN(pr.last_success_blocks) + " blocks, " + fmtBytes(numOrNull(pr.last_success_bytes) || 0) + " reported" + (numOrNull(pr.last_success_at) != null ? " (observed " + fmtDateTime(pr.last_success_at) + ")" : "");
  } else if (numOrNull(pr.gave_back_bytes) != null) {
    pruneSub += " · startup reclaim gave back " + fmtBytes(pr.gave_back_bytes);
  } else {
    pruneSub += " · no successful prune observed yet";
  }

  // ---- reserve-first warning (visible, never collapsed)
  const reserveWarn = fc.reserve_first === true && activePhases.indexOf(phase) >= 0
    ? `<div class="banner ${phase === "filling" ? "warn" : "bad"} mt8" data-saver-warning="reserve">${icon("alert")}<div class="bn-body"><b>Stop reserve reached before the retention window fills.</b> ${rf != null ? "At the current measured rate the " + reserveS + " stop reserve is reached in " + esc(fcDays(rf)) + (eligDays != null && phase === "filling" ? " (the window itself needs ≈" + esc(fcDays2(eligDays)) + " days)" : "") + "." : "The remaining time is unknown because no measured allocation rate is available."} Low-storage protection stops the node gracefully below the reserve; the retention forecast does not change it.</div></div>`
    : "";
  const pruneWarn = pr.last_error
    ? `<div class="saver-reason bad" data-saver-warning="prune">Prune error: ${esc(String(pr.last_error))}</div>`
    : "";

  // ---- constant-rate scenario (subordinate, explicitly not a forecast or an expiry date)
  let scenarioHtml = "";
  if (sc.applicable === true && numOrNull(sc.days) != null) {
    const range = numOrNull(sc.low_days) != null && numOrNull(sc.high_days) != null ? " (range ~" + fcDays2(sc.low_days) + "–" + fcDays2(sc.high_days) + " days at the measured rate quartiles)" : "";
    scenarioHtml = `<div class="saver-scenario" data-saver-scenario><b>Constant-rate scenario:</b> ~${esc(fcDays2(sc.days))} days to the ${esc(reserveS)} stop reserve${esc(range)} — assumes the current ${esc(fcRate(sc.rate_bytes_per_day))} fill rate continues unchanged. It is not a forecast, a projection of post-fill growth, or an expiry date.</div>`;
  }

  // ---- details rows
  const rightNow = fc.finalized_height != null ? " · finalized height " + fmtN(fc.finalized_height) : "";
  const reorgRow = "horizon " + fmtN(numOrNull(rg.horizon_blocks) || 0) + " blocks · derived base " + fmtN(numOrNull(rg.base_derived) || 0) + " = max(tip − horizon, finalized)" + rightNow + (numOrNull(rg.rpc_horizon_blocks) != null ? " · z0d reorg stats horizon " + fmtN(rg.rpc_horizon_blocks) : "") + (numOrNull(rg.beyond_horizon) != null ? " · beyond-horizon reorgs reported " + fmtN(rg.beyond_horizon) : "") + (numOrNull(rg.deepest) != null ? " · deepest " + fmtN(rg.deepest) : "");
  const ckRow = ck.known === true
    ? "height " + fmtN(ck.bundled_height) + " (bundled core checkpoint; cap " + fmtN(ck.cap != null ? ck.cap : 0) + " for checkpoint-only profiles)"
    : "unknown — the running core version does not match the bundled core, so no checkpoint height is claimed";
  const basisRow = (FC_BASIS[fc.cutoff_basis] || "unknown") + (pol.depth != null ? " · depth " + fmtN(pol.depth) + " blocks" : "") + " · window full: " + (fc.window_full === true ? "yes" : "no") + " · fill complete observed: " + (fc.fill_complete === true ? "yes" : "no") + (fc.scan_age_secs != null ? " · store scan " + fc.scan_age_secs + " s old" : "");
  const postFillDetail = pf.rate_state === "measured"
    ? "measured over the post-fill window (" + (numOrNull(pf.measured_window_min) || 0) + " min, " + (numOrNull(pf.measured_samples) || 0) + " samples)"
    : pf.rate_state === "projection"
      ? "projection from digest records (" + (pf.cache_capped ? "statements cache at its cap: no statements growth modelled" : "statements index growth modelled") + ") — not measured"
      : "unknown — no comparable post-fill measurement yet";
  const fcLimitNote = "The oldest full-proof height comes from the scanned blocks.z0 records, never from the compiled checkpoint list (a checkpoint list upgrade does not establish which local proofs are present). Prune-log lines carry no z0d timestamps: observed times are when the dashboard first saw the change. Saved bytes are never added together.";

  return {
    fc, phase, reason, label, meta,
    tone: meta.tone, dot: meta.dot, chipCls: fcChipCls(meta.tone),
    summary: String(fc.summary || ""),
    headline: String(fc.headline || ""),
    reserveS, reserveWarn, pruneWarn, scenarioHtml,
    timeText, timeSub, timeTone,
    phaseSub, eligText, eligSub, fillText, fillSub, freeText, freeSub,
    pg, growthSub, pfText, pfSub, pfTone,
    chainText, chainSub, pruneText, pruneSub,
    reorgRow, ckRow, basisRow, postFillDetail, fcLimitNote,
    cutoffText: cutoff != null ? "≤ " + fmtN(cutoff) + " (tip " + fmtN(numOrNull(fc.tip_height) || 0) + ")" : null,
    prefillText: pf.rate_state === "projection" && numOrNull(pf.model_bytes_per_day) != null ? "≈" + fmtBytes(pf.model_bytes_per_day) + "/day" : "unknown",
  };
}
function saverGrowthLogical(st) {
  const val = mbToBytes(st.growth_measured_logical_mb_per_day != null ? st.growth_measured_logical_mb_per_day : st.growth_mb_per_day);
  const win = num(st.growth_window_min);
  if (val != null && win && win > 0) return { text: fmtBytes(val) + "/day", sub: "measured file length of blocks.z0 · " + win + " min window (not the physical allocation)" };
  return { text: "Collecting samples", sub: "measured file length of blocks.z0" };
}
function saverBytesMiB(bytes) {
  const b = num(bytes);
  return b != null && b >= 0 ? (b / 1048576).toFixed(1) : null;
}
function saverCacheInfo(st, fc) {
  const capMb = num(st.statements_cache_limit_mb);
  const sizeB = num(st.statements_bytes);
  const on = st.statements_cache_enabled === true;
  const c = fc && fc.cache ? fc.cache : null;
  const saturated = !!(c && c.saturated === true);
  const failed = !!(c && c.failed === true);
  if (!on) {
    const sizeMiB = sizeB != null ? saverBytesMiB(sizeB) : null;
    return { on: false, tone: "neutral", text: "Unbounded", sub: sizeMiB != null ? "current statements index " + sizeMiB + " MiB · no limit (stock)" : "no limit (stock)" };
  }
  const sizeMiB = sizeB != null ? saverBytesMiB(sizeB) : null;
  if (failed) {
    // The node confirmed at startup that the bounded cache could not be compacted and runs the
    // stock unbounded index until its next start: never claim the 256 MiB bound is active.
    return { on: true, tone: "warn", text: "Unbounded (fallback)", sub: "startup compaction failed: running unbounded until the next node start" + (sizeMiB != null ? " · current statements index " + sizeMiB + " MiB" : "") + " · one-time compaction is separate" };
  }
  const pct = sizeB != null && capMb && capMb > 0 ? (sizeB / (capMb * 1048576)) * 100 : (c && c.pct != null ? Number(c.pct) : null);
  let sub = (pct != null ? pct.toFixed(1) + "% of limit" : "limit " + fmtN(capMb) + " MiB") + " · oldest entries dropped first";
  if (saturated) sub += " · at limit — write amplification, not growth";
  if (sizeMiB != null) sub += " · startup compaction is separate";
  if (failed) sub += " · startup compaction failed: running unbounded until the next node start";
  return {
    on: true,
    tone: pct != null && pct >= 90 ? "warn" : "ok",
    text: (sizeMiB != null ? sizeMiB + " / " : "") + fmtN(capMb) + " MiB",
    sub,
  };
}
// WP2 C3 (F077): hole-punch capability is tri-state: true supported, false unsupported, null /
// missing = the dashboard's probe has no answer yet (it is retrying).
function punchText(v) {
  return v === true ? "supported" : v === false ? "unsupported" : "unknown (checking)";
}
// WP2 C3 (F076): a measured lifespan under one day (0 = at/below the reserve) is shown in words.
function daysLeftText(d, approx) {
  return d < 1 ? "less than a day" : (approx ? "~" : "about ") + Number(d).toFixed(1) + " days";
}
// WP2 C3 (F135): the node confirmed at startup that the bounded statements cache could not be
// compacted and continues with the stock unbounded index; the configured cache still matches.
function saverCacheFallback(run, cfg) {
  return !!(run && cfg && run.cacheFailed === true && run.cacheMb == null && cfg.cacheMb != null);
}
function saverPolicySame(a, b) {
  if (!a || !b) return false;
  return (
    !!a.archive === !!b.archive &&
    (a.archive || num(a.depth) != null && num(a.depth) === num(b.depth)) &&
    !!a.checkpointOnly === !!b.checkpointOnly &&
    (a.cacheMb == null ? null : Number(a.cacheMb)) === (b.cacheMb == null ? null : Number(b.cacheMb))
  );
}
function saverPolicyText(p) {
  if (!p) return "Unavailable";
  if (p.archive) return "Archive mode" + (p.cacheMb ? " · statements cache " + fmtN(p.cacheMb) + " MiB" : "");
  const parts = [];
  parts.push("depth " + fmtN(p.depth) + " blocks");
  parts.push(p.checkpointOnly ? "proofs only below the assume-valid checkpoint (z0 2.2.0 stock rule)" : "proofs past the assume-valid checkpoint (z0 3.0.0 rule)");
  parts.push(p.cacheMb ? "statements cache " + fmtN(p.cacheMb) + " MiB" : "unbounded statements index");
  return parts.join(" · ");
}
function saverExplanation(p, cacheFailed) {
  if (!p) return "Storage Saver status is unavailable.";
  if (p.archive) return "Archive mode is on: every block is kept with its proofs and no space is reclaimed by pruning.";
  const cache = p.cacheMb != null && p.cacheMb > 0;
  const d = fmtN(p.depth);
  // WP2 C3 review (F135): the node confirmed at startup that the bounded statements cache could
  // not be compacted and runs the stock unbounded index until its next start. An Active one-day
  // profile must explain itself as the one-day profile with the unbounded cache, never as
  // "Gabara Storage Saver is off. Stock default of z0 3.0.0".
  const failedNote = cacheFailed ? " The statements cache could not be compacted at startup, so the node runs the unbounded statements index until the next node start." : "";
  if (p.checkpointOnly) {
    return "Gabara Storage Saver is off. Stock retention (z0 2.2.0): full proofs are kept for the latest " + d + " blocks (two weeks) and are only pruned below the assume-valid checkpoint" + (cache ? "; statements cache " + fmtN(p.cacheMb) + " MiB." + failedNote : "; statements cache unbounded." + failedNote);
  }
  if (!cache && num(p.depth) === 2880) {
    if (cacheFailed) {
      return "One-day profile (upstream z0 3.0.0 default): one day of proofs (2,880 blocks)." + failedNote;
    }
    return "Gabara Storage Saver is off. Stock default of z0 3.0.0: one day of proofs (2,880 blocks) and an unbounded statements cache.";
  }
  return "Full proofs are kept for the latest " + d + " blocks. Older proofs are rewritten to digest form and may be removed; a reorganisation deeper than " + d + " blocks is not followed." + (cacheFailed && !cache ? failedNote : "");
}
function saverFlagsText(p) {
  if (!p) return "—";
  const parts = [];
  if (p.archive) parts.push("--archive");
  else {
    if (!p.checkpointOnly && !p.cacheMb && num(p.depth) === 2880) return "stock defaults (no Storage Saver flags)";
    parts.push("--prune-depth " + Number(p.depth));
    if (p.checkpointOnly) parts.push("--prune-checkpoint-only");
  }
  if (p.cacheMb) parts.push("--statements-cache-mb " + Number(p.cacheMb));
  return parts.length ? parts.join(" ") : "stock defaults (no Storage Saver flags)";
}
function saverShortLabel(info) {
  switch (info && info.state) {
    case "active":
      return "Storage Saver Active";
    case "waiting":
      return "Storage Saver: waiting for initial sync";
    case "pending":
      return "Storage Saver: activation pending";
    case "error":
      return "Storage Saver: error";
    default:
      return "Storage Saver off";
  }
}
// Gabara Storage Saver status (rc11). The dashboard reports `storage_saver` (state, label,
// sub, detail, switch_on, auto, user, verified); the five displayed states map to the coloured
// dots: 🟢 Active · 🔵 Waiting for initial sync · 🟡 Activation pending · ⚪ Disabled · 🔴 Error.
// When an older status has no storage_saver object, the legacy storage fields are mapped into
// the same five states. Network finality is reported separately and is never required.
function saverInfo(st, s) {
  st = st || {};
  s = s || S.status || {};
  const node = s.node || {};
  const sys = s.system || {};
  const est = sys.storage_est || {};
  const fin = (S.node && S.node.finality) || s.finality || {};
  const finHeight = num(st.finalized_height != null ? st.finalized_height : fin.finalized_height) || 0;
  const finMode = fin.mode || "";
  const finalityOn = finMode && finMode !== "none" ? true : finHeight > 0;
  const nodeRunning = node.running === true;
  const paused = est.low_storage_stop === true;
  const known = st.prune_running_known === true;
  const unavailableBase = !st || (st.prune_running_known == null && st.prune_enabled == null && st.prune_depth == null);
  const run = known
    ? {
        archive: st.prune_running_archive === true,
        explicit: st.prune_running_explicit === true,
        depth: num(st.prune_running_depth),
        withoutFinality: st.prune_running_without_finality === true,
        checkpointOnly: st.prune_running_checkpoint_only === true,
        // WP2 C3 review (F135): keep a JSON null cache as null (num(null) is 0) so an
        // un-compactable cache (statements_cache_running_mb null with prune_running_cache_failed
        // true) is recognised by saverCacheFallback instead of looking like a 0 MiB cache.
        cacheMb: numOrNull(st.statements_cache_running_mb),
        cacheFailed: st.prune_running_cache_failed === true,
      }
    : {
        archive: st.archive === true,
        explicit: st.past_checkpoint === true,
        depth: num(st.prune_depth),
        withoutFinality: st.prune_without_finality === true,
        checkpointOnly: st.prune_checkpoint_only === true,
        cacheMb: st.statements_cache_enabled === true ? numOrNull(st.statements_cache_limit_mb) : null,
      };
  const cfg = {
    archive: st.prune_configured_archive != null ? st.prune_configured_archive === true : run.archive,
    explicit: st.prune_configured_explicit != null ? st.prune_configured_explicit === true : run.explicit,
    depth: st.prune_configured_depth !== undefined ? num(st.prune_configured_depth) : num(st.prune_depth),
    withoutFinality: st.prune_configured_without_finality != null ? st.prune_configured_without_finality === true : run.withoutFinality,
    checkpointOnly: st.prune_configured_checkpoint_only != null ? st.prune_configured_checkpoint_only === true : run.checkpointOnly,
    cacheMb: st.statements_cache_configured_mb !== undefined ? numOrNull(st.statements_cache_configured_mb) : st.statements_cache_enabled === true ? numOrNull(st.statements_cache_limit_mb) : null,
  };
  const pending = st.prune_pending_restart === true || (nodeRunning && known && !saverPolicySame(run, cfg) && !saverCacheFallback(run, cfg));
  const ss = s.storage_saver && typeof s.storage_saver === "object" ? s.storage_saver : null;
  let state = "disabled";
  let sub = "disabled";
  let detail = "";
  let switchOn = false;
  let auto = false;
  let user = "auto";
  let verified = false;
  if (ss && SAVER_STATES[ss.state]) {
    state = ss.state;
    sub = String(ss.sub || state);
    detail = String(ss.detail || "");
    switchOn = ss.switch_on === true;
    auto = ss.auto === true;
    user = String(ss.user || "auto");
    verified = ss.verified === true;
  } else {
    // Legacy fallback for status payloads without storage_saver.
    const pruningOn = !run.archive && run.explicit;
    if (unavailableBase) {
      state = "error"; sub = "unavailable"; detail = "Storage telemetry is not available from the dashboard.";
    } else if (paused) {
      state = "error"; sub = "paused"; detail = "Low-storage stop is active — the node is paused to protect your data.";
    } else if (!nodeRunning) {
      if (cfg.explicit || cfg.cacheMb) { state = "pending"; sub = "pending-restart"; detail = "The saved Storage Saver profile applies when the node starts."; }
      else { state = "disabled"; sub = "disabled"; detail = "Gabara Storage Saver is off."; }
    } else if (!known) {
      state = "error"; sub = "unavailable"; detail = "The running node's startup log is unavailable, so the applied storage policy cannot be confirmed.";
    } else if (pending) {
      state = "pending"; sub = "pending-restart"; detail = "Saved settings differ from the running node. Restart the node to apply the saved profile.";
    } else if (st.last_prune_error) {
      state = "error"; sub = "failing"; detail = String(st.last_prune_error);
    } else if (pruningOn && st.punch_supported === false) {
      state = "error"; sub = "unsupported"; detail = "The data filesystem does not support hole punching, so pruning cannot release space on this volume.";
    } else if (pruningOn) {
      state = "active"; sub = "active";
    } else if (run.archive && !known) {
      state = "disabled"; sub = "disabled"; detail = "Archive mode keeps every block with its proofs.";
    } else {
      state = "disabled"; sub = "disabled";
    }
    switchOn = state === "active" || (state === "pending" && !!(cfg.explicit && !cfg.archive));
  }
  const meta = saverMeta(state);
  const pol = state === "active" || sub === "failing" || sub === "unsupported" ? run : cfg;
  const elig = num(st.eligible_height);
  const maxDigest = num(st.max_digest_height);
  const minWhole = num(st.min_whole_height);
  const nothingEligible = elig == null || elig <= 0 || (maxDigest != null && minWhole != null && maxDigest >= elig && minWhole > elig);
  let reason = detail;
  if (state === "active" && !detail) {
    if (nothingEligible) reason = "Waiting for eligible blocks.";
    else reason = "Eligible up to height " + fmtN(elig) + ".";
  }
  const expl = state !== "active" && detail ? detail : saverExplanation(pol, run.cacheFailed === true);
  const errNote = st.last_prune_error && sub !== "failing" ? String(st.last_prune_error) : "";
  return {
    state, sub, label: meta.label, tone: meta.tone, dot: meta.dot, detail, reason, errNote,
    switchOn, auto, user, verified,
    run, cfg, pol, known, nodeRunning, paused, pending, finalityOn, finHeight,
    explanation: expl,
    policyText: saverPolicyText(pol),
    flagsText: saverFlagsText(pol),
    eligText: elig == null ? "—" : elig <= 0 ? "0 — waiting for eligible blocks" : "≤ " + fmtN(elig) + " (tip " + fmtN(st.tip_height) + ")",
    nothingEligible,
    short: "",
    customPolicy: ss ? ss.custom_policy === true : false,
    saverManaged: ss ? ss.saver_managed === true : false,
  };
}
function storageSaverHtml(st, opts) {
  opts = opts || {};
  const s = opts.status || S.status || {};
  const info = saverInfo(st, s);
  info.short = saverShortLabel(info);
  const fv = saverForecastView(st, s);
  const chipCls = fcChipCls(info.tone);
  const finChip = `<span class="chip ${info.finalityOn ? "ok" : "neutral"}" data-saver-finality title="Network finality is a network-wide protocol state, separate from Gabara Storage Saver and never required for it.">Network finality · ${info.finalityOn ? "Active" : "Inactive"}</span>`;
  const setupChip = `<span class="chip ${chipCls}" data-saver-status title="${esc(info.policyText)}" aria-label="${esc(STORAGE_SAVER_NAME + " status: " + info.label)}"><span class="sv-dot" data-saver-dot="${esc(info.state)}">${info.dot}</span> ${esc(info.label)}</span>`;
  const metric = (k, v, sub, tone, attr, valAttr) =>
    `<div class="saver-metric ${tone || ""}"><span class="sk">${esc(k)}</span><span class="sv"${attr ? " " + attr : ""}>${valAttr ? `<span ${valAttr}>${esc(v)}</span>` : esc(v)}</span><span class="ss">${esc(sub || "")}</span></div>`;
  const pendingRows = info.state === "pending"
    ? `${krow("Saved profile", esc(saverPolicyText(info.cfg)) + " — not yet loaded by the node")}${krow("Running node", info.known ? esc(saverPolicyText(info.run)) : "not confirmed yet (no current startup banner / replaying)")}`
    : info.customPolicy === true && info.state === "disabled"
      ? krow("Configured vs running", info.known ? (info.pending ? "different — Storage Saver does not restart the node; restart it yourself to apply the hand-edited policy" : "running node matches the custom policy") : "running node policy not confirmed")
      : krow("Configured vs running", info.known ? (info.pending ? "different — restart required" : "running node matches the saved profile") : "running node policy not confirmed");
  const ca = saverCacheInfo(st, fv ? fv.fc : null);
  const errLine = info.errNote ? `<div class="saver-reason bad" data-saver-error>${esc(info.errNote)}</div>` : "";
  const riskLine = "Older proofs may be permanently removed. Disabling Storage Saver cannot restore proofs that were already removed — see <b>How pruning affects recovery</b>.";
  const recovery = `<details class="saver-details saver-recovery" ${detAttr("saver-recovery")}>
    <summary>How pruning affects recovery</summary>
    <div class="saver-note" style="margin-top:8px"><b>Older proofs may be permanently removed. Disabling Storage Saver cannot restore proofs that were already removed.</b> Independent verification of those proofs requires a backup containing them or an available peer that still has them.</div>
    <div class="saver-note"><b>Equivocation evidence:</b> attestation and registration proofs in blocks older than the retention depth are removed, so slashing evidence for those blocks cannot be built from this node's store; run an archive node or obtain the proofs from a peer. Attesting, claiming, exiting and withdrawing are unaffected.</div>
    <div class="saver-note">A reorganisation deeper than the retention window (reorg horizon in the details above) is not followed. The ON/OFF switch (here, in Settings → Storage and in Node &amp; Storage → Storage) controls the Storage Saver profile. If a change needs a restart, the app performs one controlled, graceful restart when no wallet operation or voting duty is in progress. Technical details: <code>docs/PRUNING.md</code>.</div>
  </details>`;
  if (!fv) {
    return `<section class="saver-card mt16" data-storage-saver data-saver-state="${esc(info.state)}" data-saver-sub="${esc(info.sub)}" data-saver-phase="" role="region" aria-label="Gabara Storage Saver">
    <div class="saver-head">
      <div class="card-ic">${icon("filter")}</div>
      <h2>${STORAGE_SAVER_NAME}</h2>
      <span class="sp"></span>
      <div class="saver-badges">${setupChip}${finChip}</div>
    </div>
    <p class="saver-explain" data-saver-summary data-saver-explain>${esc(info.explanation)}</p>
    <div class="saver-reason info" data-saver-forecast-unavailable>Forecast unavailable — the dashboard did not report a retention forecast (older backend). No numbers are shown.</div>
    ${saverForecastV2Html(st)}
    ${info.reason && info.reason !== info.explanation ? `<div class="saver-reason ${info.tone === "bad" ? "bad" : info.tone === "warn" ? "warn" : info.tone === "info" ? "info" : ""}" data-saver-reason>${esc(info.reason)}</div>` : ""}
    ${errLine}
    <div class="saver-note">${riskLine}</div>
    ${recovery}
  </section>`;
  }
  const tiles = [
    metric("Retention phase", fv.label, fv.phaseSub, fv.tone === "bad" ? "bad" : fv.tone, "data-saver-phase-metric", ""),
    metric("Time to the " + fv.reserveS + " stop reserve", fv.timeText, fv.timeSub, fv.timeTone === "ok" ? "ok" : fv.timeTone === "warn" ? "warn" : fv.timeTone === "info" ? "info" : "", "data-saver-reserve", "data-saver-headline"),
    metric("Eligibility", fv.eligText, fv.eligSub, "", "data-saver-elig", ""),
    metric("Additional fill", fv.fillText, fv.fillSub, "", "data-saver-fill", ""),
    metric("Free space now → at fill end", fv.freeText, fv.freeSub, fv.fc.reserve_first === true ? "warn" : "", "data-saver-free", ""),
    metric("Measured allocated growth (app-wide)", fv.pg.text, fv.growthSub, fv.pg.tone === "ok" ? "ok" : fv.pg.tone === "info" ? "info" : fv.pg.tone === "warn" ? "warn" : "", "data-saver-growth", ""),
    metric("Post-fill growth", fv.pfText, fv.pfSub, fv.pfTone, "data-saver-postfill", ""),
    metric("Chain file (blocks.z0 only)", fv.chainText, fv.chainSub, "", "data-saver-chain", ""),
    metric("Prune passes reported", fv.pruneText, fv.pruneSub, "", "data-saver-logged", ""),
    metric("Statements cache", ca.text, ca.sub, ca.tone, "data-saver-cache", ""),
  ].join("");
  const details = `<details class="saver-details" open>
    <summary>Retention, pruning &amp; forecast details</summary>
    <div class="rows tight" style="margin-top:8px">
      ${krow("Effective policy", esc(info.policyText))}
      ${krow("CLI flags", `<code>${esc(info.flagsText)}</code>`)}
      ${krow("z0d.json keys", "<code>prune_depth</code>, <code>prune_without_finality</code>, <code>statements_cache_mb</code> (and <code>archive</code>) in <code>data/z0d.json</code>")}
      ${krow("Eligible height", esc(fv.cutoffText || info.eligText))}
      ${krow("Eligibility basis", esc(fv.basisRow))}
      ${krow("Reorg horizon / base", esc(fv.reorgRow))}
      ${krow("Assume-valid checkpoint", esc(fv.ckRow))}
      ${krow("Network finality", (info.finalityOn ? "Active" : "Inactive") + (info.finHeight ? " · finalized height " + fmtN(info.finHeight) : " · finalized height 0") + " — not required for Storage Saver")}
      ${krow("Filesystem", esc(String(st.fs_type || "—")) + " · hole punch " + punchText(st.punch_supported))}
      ${krow("Post-fill measurement", esc(fv.postFillDetail))}
      ${pendingRows}
      ${krow("Prune events in log", fmtN(st.prune_events_in_log) + (st.last_prune_event ? " · last: " + String(st.last_prune_event).trim() : ""))}
      ${st.last_prune_error ? krow("Last prune error", esc(String(st.last_prune_error)), "bad") : ""}
      ${krow("Statements cache", ca.on ? esc(ca.text) + " — " + esc(ca.sub) + "; misses rebuilt from blocks.z0; the one-time startup compaction is not added to reclaimed bytes" : "unbounded (stock)")}
      ${krow("App-wide vs chain-only", "Measured allocated growth is the whole app data directory (StoragePolicy samples); the Chain file tile is blocks.z0 alone (logical length, allocated blocks, punched bytes). Separate scopes, shown separately, never added.")}
      ${krow("Forecast limits", esc(fv.fcLimitNote))}
      ${krow("Upstream distinction", "Gabara Storage Saver is Gabara's own local storage feature layered on the official z0 node's pruning and statements index. It does not change consensus, proof verification, block ids or protocol rules and is not an official Z0 feature; long-term reliability is not guaranteed.")}
    </div>
  </details>`;
  return `<section class="saver-card mt16" data-storage-saver data-saver-state="${esc(info.state)}" data-saver-sub="${esc(info.sub)}" data-saver-phase="${esc(fv.phase)}" role="region" aria-label="Gabara Storage Saver">
    <div class="saver-head">
      <div class="card-ic">${icon("filter")}</div>
      <h2>${STORAGE_SAVER_NAME}</h2>
      <span class="sp"></span>
      <div class="saver-badges">
        <span class="chip ${fv.chipCls}" data-saver-phase-chip title="${esc(fv.phaseSub || fv.label)}"><span class="sv-dot" data-saver-phase-dot="${esc(fv.phase)}">${fv.dot}</span> ${esc(fv.label)}</span>
        ${setupChip}
        ${finChip}
      </div>
    </div>
    <p class="saver-explain" data-saver-summary${info.state === "active" ? " data-saver-explain" : ""}>${esc(fv.summary)}</p>
    ${info.state !== "active" && info.detail && info.detail !== fv.summary ? `<div class="saver-reason ${info.tone === "bad" ? "bad" : info.tone === "warn" ? "warn" : info.tone === "info" ? "info" : ""}" data-saver-detail data-saver-explain>${esc(info.detail)}</div>` : ""}
    ${fv.reserveWarn}
    ${fv.pruneWarn}
    ${errLine}
    ${fv.scenarioHtml}
    <div class="saver-metrics">${tiles}</div>
    ${saverForecastV2Html(st)}
    <div class="saver-note">Punched allocation bytes, prune-log-reported bytes and the one-time statements-cache startup compaction are separate figures and are never added together. A model projection is labelled as a projection, not a measurement. A checkpoint list upgrade does not establish which local proofs are stored.</div>
    <div class="saver-note">${riskLine}</div>
    ${details}
    ${recovery}
  </section>`;
}

// Permanent ON/OFF switch for Gabara Storage Saver (rc11): shown in Settings → Storage and in
// Node & Storage → Storage / Pruning. Status uses the five coloured-dot states; the switch posts
// the user's explicit decision to /api/storage/saver. One line: the forecast summary (or the
// legacy explanation); the full forecast, policy and recovery details live in the saver card.
function saverSwitchHtml(st, s) {
  const info = saverInfo(st, s || S.status || {});
  const fc = fcOf(st);
  const on = info.switchOn === true;
  const chipCls = fcChipCls(info.tone);
  const line = fc && fc.summary ? String(fc.summary) : info.explanation;
  return `<div class="card saver-switch-card mt16" data-saver-switch-card>
    <div class="lrow wrap">
      <div class="lr-ic neutral">${icon("filter")}</div>
      <div class="lr-main">
        <div class="lr-t">${STORAGE_SAVER_NAME}</div>
        <div class="lr-s"><span class="chip ${chipCls}" data-saver-status><span class="sv-dot" data-saver-dot="${esc(info.state)}">${info.dot}</span> ${esc(info.label)}</span></div>
        <div class="lr-s mt8" data-saver-switch-detail>${esc(line)}</div>
        <div class="lr-s mt8"><b>Older proofs may be permanently removed. Disabling Storage Saver cannot restore proofs that were already removed.</b> The card below has the retention forecast, policy and recovery details.${info.customPolicy ? " Your data/z0d.json storage configuration is a custom or archive policy: Storage Saver never overwrites it and does not restart the node for it; an explicit, confirmed Storage Saver profile replaces it once." : ""}</div>
      </div>
      <div class="lr-right">
        <button class="switch ${on ? "on" : ""}" id="saverSwitch" role="switch" aria-checked="${on}" aria-label="${STORAGE_SAVER_NAME} on or off" data-saver-switch data-on="${on}" onclick="toggleStorageSaver()"></button>
        <div class="note center mt8">${on ? "ON" : "OFF"}</div>
      </div>
    </div>
  </div>`;
}

let saverToggleBusy = false;
async function toggleStorageSaver() {
  if (saverToggleBusy) return;
  const s = S.status || {};
  const info = saverInfo(s.storage || {}, s);
  const want = !(info.switchOn === true);
  const ok = await confirmDlg(
    want
      ? {
          title: "Enable Gabara Storage Saver?",
          icon: "filter",
          body:
            "<b>Older proofs may be permanently removed.</b> Storage Saver keeps full proofs for the latest <b>20,160 blocks</b> and allows pruning before network finality is active; it also limits the statements cache to <b>256 MiB</b>.<br><br>" +
            "Disabling Storage Saver later stops future pruning but <b>cannot restore proofs that were already removed</b>. The change is saved to <code>data/z0d.json</code> and applied with one controlled, graceful node restart when it is safe (not during a wallet operation or voting duty)." +
            (info.customPolicy
              ? (info.cfg && info.cfg.archive
                  ? "<br><br><b>Archive mode is on in data/z0d.json.</b> Enabling Storage Saver switches archive mode off and replaces those storage keys with the Storage Saver profile."
                  : info.saverManaged
                    ? "<br><br><b>The storage keys in data/z0d.json are not Storage Saver's current profile</b> (a different or older profile, or a hand edit). Enabling writes the Storage Saver profile in their place."
                    : "<br><br><b>A custom storage configuration is in data/z0d.json.</b> Enabling Storage Saver replaces those storage keys with the Storage Saver profile.")
              : ""),
          confirmText: "Enable Storage Saver",
        }
      : {
          title: "Disable Gabara Storage Saver?",
          icon: "filter",
          danger: true,
          body: info.customPolicy
            ? (info.cfg && info.cfg.archive
                ? "Storage Saver will be turned off. <b>Archive mode is on in data/z0d.json</b> and is kept unchanged — Storage Saver does not modify data/z0d.json and does not restart the node.<br><br>Your saved decision is remembered and automatic activation will not turn it back on."
                : info.saverManaged
                  ? "<b>Your storage configuration in data/z0d.json is kept unchanged</b> — Storage Saver does not modify it when it is turned off and does not restart the node. <b>Proofs that were already removed cannot be restored.</b><br><br>Your saved decision is remembered and automatic activation will not turn it back on."
                  : "<b>Your custom storage configuration is kept unchanged</b> — Storage Saver does not modify data/z0d.json when it is turned off and does not restart the node. <b>Proofs that were already removed cannot be restored.</b><br><br>Your saved decision is remembered and automatic activation will not turn it back on.")
            : "Future proof pruning uses the <b>stock retention profile</b> (z0 2.2.0): full proofs for the latest <b>40,320 blocks</b> (two weeks), pruned only below the assume-valid checkpoint, with an unbounded statements cache. This keeps more proofs than the z0 3.0.0 factory default (one day, 2,880 blocks).<br><br><b>Proofs that were already removed cannot be restored</b> by disabling Storage Saver or rolling back the app. Your saved decision is remembered and automatic activation will not turn it back on.",
          confirmText: "Disable Storage Saver",
        }
  );
  if (!ok) return;
  saverToggleBusy = true;
  try {
    await postJ("/api/storage/saver", { enabled: want });
    toast(want ? "Storage Saver enabled — activation is pending" : info.customPolicy ? "Storage Saver disabled — your storage configuration is unchanged" : "Storage Saver disabled — a graceful restart applies it", "ok", 3400);
  } catch (e) {
    toast(e && e.message ? e.message : "Could not change Storage Saver", "bad", 4200);
  } finally {
    saverToggleBusy = false;
  }
  try {
    await refreshStatus(true);
  } catch (e) {}
  renderView(true);
}

// Optional storage retention profiles (v3.0.0): each is an explicit, consented choice posted to
// /api/storage/profile. The one-day profile keeps the upstream z0 3.0.0 default depth (2,880
// blocks) with the 256 MiB statements cache; the seven-day profile is Storage Saver ON; stock
// is the z0 2.2.0 retention (40,320 blocks, proofs only below the checkpoint, unbounded cache).
function saverProfilesHtml(st, s) {
  const info = saverInfo(st, s || S.status || {});
  const cur = info.pol || {};
  const is = (depth, ck, cache) => !cur.archive && num(cur.depth) === depth && !!cur.checkpointOnly === ck && (cache ? num(cur.cacheMb) === 256 : !cur.cacheMb);
  const chip = (ok) => (ok ? `<span class="chip ok">current</span>` : "");
  return `<div class="card mt16" data-saver-profiles>
    <div class="card-h"><div class="card-ic">${icon("filter")}</div><h2>Storage retention profiles</h2><span class="sp"></span><span class="chip neutral">optional</span></div>
    <div class="rows tight">
      <div class="note">Full proofs are kept for the newest blocks and older proofs are rewritten to digest form. Removing proofs is irreversible, and a reorganisation is followed only as deep as the proofs kept.</div>
      <div class="rowf wrap" style="gap:8px;flex-wrap:wrap">
        <button class="btn btn-ghost" data-profile="seven-day" onclick="setStorageProfile('seven-day')" ${is(20160, false, true) ? "disabled" : ""}>Seven days · 20,160 blocks ${chip(is(20160, false, true))}</button>
        <button class="btn btn-ghost" data-profile="one-day" onclick="setStorageProfile('one-day')" ${is(2880, false, true) ? "disabled" : ""}>One day · 2,880 blocks (upstream default) ${chip(is(2880, false, true))}</button>
        <button class="btn btn-ghost" data-profile="stock" onclick="setStorageProfile('stock')" ${is(40320, true, false) ? "disabled" : ""}>Stock · 40,320 blocks, checkpoint only ${chip(is(40320, true, false))}</button>
      </div>
      <div class="note"><b>Seven days</b> is the Gabara Storage Saver profile (256 MiB statements cache). <b>One day</b> is the upstream z0 3.0.0 default depth with the same 256 MiB cache: only about one day of full proofs is kept and a reorganisation deeper than 2,880 blocks is not followed — choose it only if you accept that. <b>Stock</b> keeps two weeks of proofs (40,320 blocks), pruned only below the assume-valid checkpoint, with an unbounded statements cache (the z0 2.2.0 default, preserved for existing installations).</div>
    </div>
  </div>`;
}

/* WP4 F079: Settings → Storage "Storage Saver profile" row, rendered from the actual configured
   profile (saverInfo().cfg — fresh installs arm the one-day 2,880-block profile; the switch ON
   profile is seven days / 20,160 blocks + 256 MiB cache; OFF writes the stock retention profile
   40,320 blocks + checkpoint-only + unbounded cache instead of removing the keys). */
function saverProfileRowHtml(info) {
  const c = (info && info.cfg) || {};
  const p = (info && info.pol) || {};
  if (c.archive === true || p.archive === true) return "archive — every block and proof is kept (pruning is off)";
  const depth = c.depth != null ? String(Math.round(num(c.depth))) : "—";
  const fin = c.withoutFinality === true ? "true" : "false";
  const cache = c.cacheMb != null ? String(Math.round(num(c.cacheMb))) : "unbounded";
  let qual;
  if (info.state === "pending") qual = "saved profile — applies when the node restarts";
  else if (info.switchOn && info.state === "active") qual = "applied on the running node";
  else if (info.switchOn) qual = "Storage Saver profile (switch ON)";
  else qual = "stock retention profile (Storage Saver OFF) — disabling writes this stock profile instead of removing the keys";
  let extra = "";
  if (info.state === "active" && info.run && info.run.cacheFailed === true) extra = " · statements cache running unbounded (startup compaction failed)";
  return `<code>prune_depth ${esc(depth)}</code> · <code>prune_without_finality ${fin}</code> · <code>statements_cache_mb ${esc(cache)}</code> — ${esc(qual + extra)}`;
}

let saverProfileBusy = false;
async function setStorageProfile(profile) {
  if (saverProfileBusy) return;
  const s = S.status || {};
  const info = saverInfo(s.storage || {}, s);
  const msgs = {
    "one-day": {
      title: "Use the one-day storage profile?",
      icon: "clock",
      danger: true,
      body:
        "<b>This prunes more than Storage Saver.</b> Only the latest <b>2,880 blocks</b> (about one day) of full proofs are kept; older proofs are rewritten to digest form and <b>cannot be restored</b>. A reorganisation deeper than 2,880 blocks is not followed. The statements cache stays bounded to 256 MiB. The profile is applied with one graceful node restart when safe.",
      confirmText: "Use the one-day profile",
    },
    "seven-day": {
      title: "Use the seven-day Storage Saver profile?",
      icon: "filter",
      body:
        "<b>Older proofs may be permanently removed.</b> Full proofs are kept for the latest <b>20,160 blocks</b> (seven days) and the statements cache is bounded to 256 MiB. Proofs already removed cannot be restored. The profile is applied with one graceful node restart when safe.",
      confirmText: "Use the seven-day profile",
    },
    stock: {
      title: "Use the stock retention profile?",
      icon: "shield",
      body:
        "Future pruning uses the z0 2.2.0 stock rule: full proofs are kept for the latest <b>40,320 blocks</b> (two weeks), pruned only below the assume-valid checkpoint, with an unbounded statements cache. <b>Proofs that were already removed cannot be restored.</b> The profile is applied with one graceful node restart when safe.",
      confirmText: "Use the stock profile",
    },
  };
  const m = msgs[profile];
  if (!m) return;
  const note = info.customPolicy
    ? (profile === "stock"
        ? (info.saverManaged ? "" : "<br><br><b>Your custom storage configuration is kept unchanged:</b> Stock turns Storage Saver off without modifying data/z0d.json.")
        : (info.cfg && info.cfg.archive
            ? "<br><br><b>Archive mode is on in data/z0d.json.</b> This profile switches archive mode off and replaces those storage keys."
            : info.saverManaged
              ? "<br><br><b>The storage keys in data/z0d.json are not Storage Saver's current profile</b> (a different or older profile, or a hand edit). This profile replaces those storage keys."
              : "<br><br><b>A custom storage configuration is in data/z0d.json.</b> This profile replaces those storage keys."))
    : "";
  if (note) m.body += note;
  const ok = await confirmDlg(m);
  if (!ok) return;
  saverProfileBusy = true;
  try {
    await postJ("/api/storage/profile", { profile });
    toast("Storage profile saved — a graceful restart applies it when safe", "ok", 3400);
  } catch (e) {
    toast(e && e.message ? e.message : "Could not save the storage profile", "bad", 4200);
  } finally {
    saverProfileBusy = false;
  }
  try {
    await refreshStatus(true);
  } catch (e) {}
  renderView(true);
}

function nodeStorage() {
  const s = S.status || {};
  const st = s.storage || {};
  const y = s.system || {};
  const z = storageStats(st, y);
  const hist = (S.history && S.history.points) || [];
  const fv = saverForecastView(st, s);
  const info = saverInfo(st, s);
  let html = "";
  if (z.lowStop) html += `<div class="banner bad mb12">${icon("alert")}<div class="bn-body"><b>Low-storage stop is active.</b> The node stopped gracefully to protect data. Free space and start it again. <button class="link-btn" onclick="openTab('node','node')">Node controls</button></div></div>`;
  else if (z.warnTier || (fv && fv.fc.reserve_first === true)) html += `<div class="banner warn mb12">${icon("alert")}<div class="bn-body"><b>Storage warning${z.warnTier ? " (" + esc(String(z.warnTier)) + ")" : ""}:</b> ${fmtBytes(z.availB != null ? z.availB : null)} free${fv && fv.fc.reserve_first === true ? " · stop reserve reached before the retention window fills" : ""}.</div></div>`;
  html += saverSwitchHtml(st, s);
  html += saverProfilesHtml(st, s);
  html += storageSaverHtml(st, { status: s });
  // capacity bar
  const pctUsed = z.usedPct != null ? z.usedPct : 0;
  html += `<div class="card"><div class="card-h"><div class="card-ic blue">${icon("drive")}</div><h2>Device Storage</h2><span class="sp"></span><span class="chip ${pctUsed > 90 ? "bad" : pctUsed > 80 ? "warn" : "ok"}">${pctUsed.toFixed(1)}% used</span></div>
    <div class="prog ${pctUsed > 90 ? "red" : pctUsed > 80 ? "amber" : ""}" style="height:12px"><i style="width:${pctUsed}%"></i></div>
    <div class="rowf mt8"><span class="note"><b>${fmtBytes(z.usedB)}</b> used</span><span class="sp"></span><span class="note"><b>${fmtBytes(z.availB)}</b> free of <b>${fmtBytes(z.totalB)}</b></span></div>
    <div class="note mt8">Units are decimal GB (1 GB = 1,000,000,000 bytes) throughout this dashboard, converted from the device's KiB/MiB values. Chain data lives in the app's private storage (<code>data/blocks.z0</code>).</div>
  </div>`;
  // growth history chart: physical allocated first, logical kept as a separately labelled series
  const ptsLog = hist.filter((p) => p && p.chain_logical != null && p.t != null);
  const ptsPhys = hist.filter((p) => p && p.chain_alloc != null && p.t != null);
  const pts = ptsPhys.length >= 3 ? ptsPhys : ptsLog;
  const growthSeries = [];
  if (ptsPhys.length >= 2) growthSeries.push({ points: ptsPhys.map((p) => [p.t, p.chain_alloc / 1e9]), color: chartColors().em, fill: ptsLog.length < 2 });
  if (ptsLog.length >= 2) growthSeries.push({ points: ptsLog.map((p) => [p.t, p.chain_logical / 1e9]), color: chartColors().blue, fill: ptsPhys.length < 2 });
  S.charts["nsGrowth"] = { kind: "line", spec: { series: growthSeries, leftFmt: (v) => v.toFixed(2) + " GB", zero: false } };
  const freePts = hist.filter((p) => p && p.stor_avail_kb != null && p.t != null);
  S.charts["nsFree"] = { kind: "line", spec: { series: [{ points: freePts.map((p) => [p.t, (p.stor_avail_kb * 1024) / 1e9]), color: chartColors().em, fill: true }], leftFmt: (v) => v.toFixed(1) + " GB", zero: false } };
  html += `<div class="grid g2 mt16">
    ${chartCard("nsGrowth", "Data Growth History", "database", "", pts.length >= 3, `<b>Collecting storage history</b><span>Samples: ${pts.length}/3. The dashboard records one sample per minute (and imported the existing soak log).</span>`, `<span><i style="background:var(--emerald)"></i> Physical allocated (GB), last 24 h</span><span><i style="background:var(--blue,#5b9dff)"></i> Logical file size (GB)</span>`, "")}
    ${chartCard("nsFree", "Free Space History", "drive", "", freePts.length >= 3, `<b>Collecting free-space history</b><span>Samples: ${freePts.length}/3.</span>`, `<span>${icon("drive", "sm")} Device free space (GB), last 24 h</span>`, "")}
  </div>`;
  // One forecast lives in the Storage Saver card above; the old duplicate "Storage Forecast &
  // Safe-Stop" card and the four stat cards are merged into it. Only the file-level database
  // facts stay here, kept separate from the app-wide forecast.
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("database")}</div><h2>Database &amp; Filesystem</h2></div>
      <div class="rows tight">
        ${krow("Chain file", `<span class="mono">${esc(String(st.chain_file || "data/blocks.z0"))}</span>`)}
        ${krow("Logical size", fmtBytes(st.chain_logical_bytes))}
        ${krow("Physical allocated", fmtBytes(st.chain_allocated_bytes))}
        ${krow("Reclaimed (punched)", fmtBytes(st.reclaimed_bytes || 0))}
        ${krow("Statements index", fmtBytes(st.statements_bytes || 0))}
        ${krow("Checkpoint file", fmtBytes(st.checkpoint_bytes || 0))}
        ${krow("Prune journal", fmtBytes(st.prune_journal_bytes || 0))}
        ${krow("Filesystem", `${esc(String(st.fs_type || "—"))} · hole punch ${punchText(st.punch_supported)}`)}
        ${krow("Whole / digest block records", fmtN(st.whole_blocks) + " / " + fmtN(st.digest_blocks) + (st.scan_truncated === true ? ` <span class="warn">(scan truncated)</span>` : ""))}
        ${krow("Digest records up to height", st.digest_blocks > 0 && st.max_digest_height != null ? fmtN(st.max_digest_height) : "—")}
        ${krow("Earliest whole block", st.min_whole_height != null ? fmtN(st.min_whole_height) : "—")}
      </div>
      <div class="note mt8"><b>Logical</b> is the file length; <b>physical</b> is what the filesystem actually allocated (st_blocks). On filesystems with hole punching (F2FS, ext4) the difference is space released by pruning. These are chain-file facts; measured allocated growth for the whole data directory is in the Storage Saver card.</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic amber">${icon("clock")}</div><h2>Storage Signals &amp; Filesystem Notes</h2></div>
      <div class="rows tight">
        ${krow("Available storage", fmtBytes(z.availB) + (z.totalB != null ? ` <span class="mut">of ${fmtBytes(z.totalB)} total</span>` : ""))}
        ${krow("Warning tier", z.warnTier ? `<span class="warn">${esc(String(z.warnTier))}</span>` : "none")}
        ${krow("Physical forecast samples", esc(physStateLabel(z)) + (z.allocSrc ? " · " + esc(String(z.allocSrc)) : "") + (z.physWindow ? " · " + esc(String(z.physWindow)) + " min window" : "") + (z.physSamples ? " · " + esc(String(z.physSamples)) + " samples" : ""))}
        ${krow("Data dir allocated / logical", fmtMiB(z.allocMB) + " / " + fmtMiB(z.logicalMB))}
        ${krow("Logical growth (blocks.z0, chain-only)", esc(saverGrowthLogical(st).text) + " — " + esc(saverGrowthLogical(st).sub))}
        ${krow("Storage Saver status", `<span data-saver-inline="${esc(info.state)}">${info.dot} ${esc(info.label)}</span> <span class="mut">— ${esc(fv ? fv.label : info.explanation)}</span>`, info.tone === "ok" ? "ok" : info.tone === "bad" ? "bad" : "")}
      </div>
      <div class="note mt8">The Android service keeps its low-storage protection unchanged: warnings at 30 / 20 / 10 / 5 GiB, one graceful stop below 5 GiB and a hold until free space is 8 GiB or more. Measured growth comes from <b>measured allocated</b> samples of the data directory (3 stable samples over 20 min); projections are labelled and never presented as measurements. The forecast never changes the profile or runs pruning.</div>
    </div>
  </div>`;
  // external storage
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic neutral">${icon("box")}</div><h2>External Storage (microSD / USB)</h2><span class="sp"></span><span class="chip neutral">Not implemented in this build</span></div><div class="note">This build stores all chain data in the app's private internal storage. Moving the data directory to a microSD card or USB SSD is not implemented in the app (a draft helper script and the constraints — exFAT has no hole punching — are described in docs/PRUNING.md). No external storage settings are exposed here because none are supported yet.</div></div>`;
  return html;
}
function nodePruning() {
  const s = S.status || {};
  const st = s.storage || {};
  return saverSwitchHtml(st, s) + saverProfilesHtml(st, s) + storageSaverHtml(st, { status: s }) + `<div class="note mt12">The switch above (also in Node &amp; Storage → Storage and Settings → Storage) saves the chosen Storage Saver profile to <code>data/z0d.json</code> and requests one graceful node restart when safe — the forecast itself never changes the profile, restarts the node or runs pruning. Forecast, policy, recovery and upstream-distinction details are in the Storage Saver card above; technical details and validation history are in <code>docs/PRUNING.md</code>.</div>`;
}
function nodeUpdates() {
  const s = S.status || {};
  const u = s.updates || null;
  let items = "";
  if (u && Array.isArray(u.items)) {
    items = `<div class="table-wrap"><table class="tbl"><thead><tr><th>Repository</th><th>Installed</th><th>Latest</th><th>Status</th></tr></thead><tbody>${u.items
      .map((it) => {
        const stt = it.latest == null ? `<span class="chip warn">check failed</span>` : it.update_available === true ? `<span class="chip warn">Update available</span>` : it.update_available === false ? `<span class="chip ok">Up to date</span>` : `<span class="chip neutral">—</span>`;
        return `<tr><td>${esc(String(it.repo || "—"))}</td><td>${esc(String(it.installed || "?"))}</td><td>${esc(String(it.latest == null ? "—" : it.latest))}</td><td>${stt}</td></tr>`;
      })
      .join("")}</tbody></table></div>`;
    if (u.error) items += `<div class="banner bad mt8">${icon("alert")}<div class="bn-body">${esc(String(u.error))}</div></div>`;
    if (u.update_available) items += `<div class="banner warn mt8">${icon("alert")}<div class="bn-body">A newer official release exists. Official releases ship x86_64 binaries only. The PC-side verified flow (<code>bash scripts/update_android.sh --build</code>) deploys only debuggable test-signed builds (<code>Z0_RELEASE=0</code>): it refuses release-signed APKs (<code>Z0_RELEASE=1</code>) and release-signed installs. An official production release is installed from the release-signed APK through the app's own in-app update (Updates card) or with <code>adb install -r</code>.</div></div>`;
    else items += `<div class="note mt8">Checked ${esc(fmtDateTime(u.checked_at))} by z0-updater (every 6 hours). Official releases are x86_64; a newer tag is rebuilt for Android on a PC.</div>`;
  } else {
    items = `<div class="empty">${icon("download")}<b>No update check yet</b><span>z0-updater runs within 2 minutes of the service starting and every 6 hours.</span></div>`;
  }
  return appUpdateCard() + `<div class="grid g2 mt16"><div class="card"><div class="card-h"><div class="card-ic blue">${icon("layers")}</div><h2>Official z0 Upstream Releases</h2><span class="sp"></span><span class="chip neutral">Separate from app updates</span></div>${items}</div>
    <div class="card"><div class="card-h"><div class="card-ic">${icon("info")}</div><h2>App Build</h2></div><div class="rows tight">${krow("Installed app", esc(String(s.app_version || "—")))}${krow("Embedded core (z0d)", esc(String(s.core_version || "—")) + (s.core_running_version ? " · running z0d reports " + esc(String(s.core_running_version)) : ""))}${krow("Upstream z0", esc(String(s.upstream_z0_version || "—")))}${krow("Dashboard", "loopback 127.0.0.1:8080 · v7 interface")}${krow("Update policy", "in-app update from the configured GitHub Releases repository (SHA-256, package, versionCode and signing identity verified; Android confirms every install). The PC verified deploy with checksum, signature, health checks and automatic rollback (<code>scripts/update_android.sh</code>) is for debuggable test-signed builds only (<code>Z0_RELEASE=0</code>).")}${krow("Release channel", "official release — experimental software, use with caution; not security-audited; see SECURITY.md")}</div></div>
  </div>`;
}

/* ------------------------------------------------------------------------------------------------
   18. SYSTEM
   ------------------------------------------------------------------------------------------------ */
function viewSystem() {
  const sub = S.sub.system || "resources";
  const s = S.status || {};
  const tabs = [["resources", "Resources", "activity"], ["services", "Services", "power"], ["diagnostics", "Diagnostics & Logs", "terminal"], ["device", "Device", "cpu"]];
  let body = "";
  if (sub === "services") body = systemServices();
  else if (sub === "diagnostics") body = systemDiagnostics();
  else if (sub === "device") body = systemDevice();
  else body = systemResources();
  return pageHead("System", "Live system health, historical charts from real one-minute samples, service controls, diagnostics and device compatibility.", "") + subtabsHtml(tabs, sub) + body;
}
function systemResources() {
  const s = S.status || {};
  const y = s.system || {};
  const hist = (S.history && S.history.points) || [];
  // WP2 C2 (F083): the live CPU source decides the label. "device" = all cores (desktop
  // /proc/stat); "z0d" = the Android app's z0d-only reading (one core = 100 %, may exceed 100 %).
  // WP2 C2 review (G9): the axis scales from the plotted history values themselves (never
  // clipped above 100 %, even when the live source is null/unreported right now).
  const cpuZ0d = y.cpu_source === "z0d";
  const cpuPts = hist.filter((p) => p && p.cpu != null).map((p) => [p.t, p.cpu]);
  const cpuMax = Math.max(100, Math.ceil(Math.max(0, ...cpuPts.map((p) => p[1])) / 100) * 100);
  const cpuSub = cpuZ0d ? "z0d CPU (one core = 100 %)" : y.cpu_source === "device" ? "device CPU (all cores)" : "source not reported";
  const chart = (id, title, ic, cls, pts, fmt, unitLabel, colorVar) => {
    S.charts[id] = { kind: "line", spec: { series: pts.length >= 2 ? [{ points: pts, color: chartColors()[colorVar || "em"], fill: true }] : [], leftFmt: fmt, zero: false } };
    if (id === "syCpu") {
      S.charts[id].spec.leftMin = 0;
      S.charts[id].spec.leftMax = cpuMax;
    }
    return chartCard(id, title, ic, "", pts.length >= 2, `<b>Collecting data</b><span>${esc(title)} needs at least two one-minute samples (${pts.length}/2).</span>`, `<span>${icon(ic, "sm")} ${esc(unitLabel)} · last 24 h</span>`, cls);
  };
  const memPts = hist.filter((p) => p && p.mem_avail_kb != null).map((p) => [p.t, (p.mem_avail_kb * 1024) / 1e9]);
  const batTempPts = hist.filter((p) => p && p.bat_temp != null).map((p) => [p.t, p.bat_temp]);
  const batLvlPts = hist.filter((p) => p && p.bat_level != null).map((p) => [p.t, p.bat_level]);
  const storPts = hist.filter((p) => p && p.stor_avail_kb != null).map((p) => [p.t, (p.stor_avail_kb * 1024) / 1e9]);
  const load = y.loadavg;
  const temps = y.temps || {};
  const tempKeys = Object.keys(temps);
  const bat = num(y.battery_level);
  const btemp = num(y.battery_temp_c);
  const th = num(y.thermal_status);
  let html = `<div class="stats six">
    ${statCard({ icon: "cpu", k: "CPU Usage", v: y.cpu_percent != null ? Number(y.cpu_percent).toFixed(1) + " %" : "—", s: cpuSub, tone: "blue" })}
    ${statCard({ icon: "memory", k: "RAM Available", v: fmtKb(y.mem_available_kb), s: "of " + fmtKb(y.mem_total_kb) + " total", tone: "" })}
    ${statCard({ icon: "thermo", k: "Battery Temperature", v: btemp != null ? btemp.toFixed(1) + " °C" : "—", s: "thermal status " + (th != null ? th + (th === 0 ? " (nominal)" : "") : "—"), tone: btemp != null && btemp >= 40 ? "amber" : "" })}
    ${statCard({ icon: "battery", k: "Battery Charge", v: bat != null ? bat + " %" : "—", s: esc(String(y.battery_status || "—")) + (y.ac_powered ? " · AC" : y.usb_powered ? " · USB" : " · battery only"), tone: y.ac_powered || y.usb_powered ? "" : "amber" })}
    ${statCard({ icon: "clock", k: "Service Uptime", v: fmtDur(y.uptime_secs), s: "device uptime · z0d " + fmtDur(s.node && s.node.uptime_secs), tone: "violet" })}
    ${statCard({ icon: "wifi", k: "Network", v: y.network_up === false ? "Down" : y.network_up === true ? "Up" : s.node && s.node.rpc_ok ? "Reachable" : "—", s: (s.node && s.node.peers && s.node.peers.count != null ? s.node.peers.count + " peer(s)" : "") + (y.ip ? " · " + esc(String(y.ip)) : ""), tone: y.network_up === false ? "red" : "" })}
  </div>`;
  html += `<div class="grid g3 mt16">
    ${chart("syCpu", "CPU Usage", "cpu", "blue", cpuPts, (v) => v.toFixed(0) + "%", cpuZ0d ? "z0d CPU % (one core = 100 %)" : "CPU %", "blue")}
    ${chart("syMem", "Available Memory", "memory", "", memPts, (v) => v.toFixed(2) + " GB", "Available RAM (GB)", "em")}
    ${chart("syTemp", "Battery Temperature", "thermo", "amber", batTempPts, (v) => v.toFixed(1) + " °C", "Battery temperature (°C)", "amber")}
    ${chart("syBat", "Battery Charge", "battery", "", batLvlPts, (v) => (Math.abs(v - Math.round(v)) < 0.05 ? v.toFixed(0) : v.toFixed(1)) + "%", "Battery level (%)", "em")}
    ${chart("syStor", "Storage Free", "drive", "blue", storPts, (v) => v.toFixed(1) + " GB", "Free space (GB)", "blue")}
    <div class="card chart-card"><div class="card-h"><div class="card-ic violet">${icon("activity")}</div><h2>Reliability (last 24 h)</h2></div>${(() => {
      const pts = hist.filter((p) => p && p.t != null);
      if (pts.length < 2) return `<div class="chart-empty"><b>Collecting data</b><span>Reliability counters need at least two one-minute samples.</span></div>`;
      let rpcDown = 0, voterDown = 0, keeperDown = 0, netDown = 0, restarts = 0, longest = 0, run = 0, noProgress = 0;
      for (let i = 0; i < pts.length; i++) {
        const p = pts[i];
        if (p.rpc_ok === false) { rpcDown++; run++; if (run > longest) longest = run; } else run = 0;
        if (p.voter_running === false) voterDown++;
        if (p.keeper_alive === false) keeperDown++;
        if (p.net_up === false) netDown++;
        // WP2 C1: a no-progress stall is the D1 progress clock (progress_stalled true), never a
        // merely late tip (p.stalled).
        if (p.progress_stalled === true) noProgress++;
        if (i > 0 && p.z0d_up != null && pts[i - 1].z0d_up != null && p.z0d_up < pts[i - 1].z0d_up) restarts++;
      }
      return `<div class="rows tight">${krow("Samples (1/min)", fmtN(pts.length) + " · " + fmtDur(pts.length * 60))}${krow("RPC unreachable samples", fmtN(rpcDown), rpcDown ? "warn" : "ok")}${krow("Longest RPC outage", fmtDur(longest * 60), longest >= 3 ? "warn" : "")}${krow("Voter-down samples", fmtN(voterDown), voterDown ? "warn" : "ok")}${krow("Keeper-down samples", fmtN(keeperDown), keeperDown ? "bad" : "ok")}${krow("Network-down samples", fmtN(netDown), netDown ? "warn" : "ok")}${krow("No-progress stall samples", fmtN(noProgress), noProgress ? "warn" : "ok")}${krow("z0d restarts (uptime resets)", fmtN(restarts), restarts ? "warn" : "ok")}${krow("Watchdog restarts since service start (app)", num(y.restarts_z0d) != null ? fmtN(y.restarts_z0d) : "—")}</div><div class="note mt8">Derived from the telemetry history; a z0d restart is detected when the z0d uptime counter goes backwards between samples. A no-progress stall sample is a height that stayed unchanged for 15 minutes or more, not a tip that is merely older than expected. Keeper-down samples count only samples in which the keeper explicitly reported NOT running; unknown (not reported) samples are not counted.</div>`;
    })()}</div>
  </div>`;
  // Current readings + unavailable metrics
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("sliders")}</div><h2>Current Readings</h2></div>
      <div class="rows tight">
        ${krow("CPU usage", y.cpu_percent != null ? Number(y.cpu_percent).toFixed(1) + " %" : "—")}
        ${krow("Load average", load ? esc(String(load)) : `<span class="mut">Not available on the Android app sandbox</span>`)}
        ${krow("RAM available / total", fmtKb(y.mem_available_kb) + " / " + fmtKb(y.mem_total_kb))}
        ${krow("Swap free / total", fmtKb(y.swap_free_kb) + " / " + fmtKb(y.swap_total_kb))}
        ${krow("Storage free / total", fmtKb(y.storage_avail_kb) + " / " + fmtKb(y.storage_total_kb))}
        ${krow("Battery", bat != null ? bat + " % · " + esc(String(y.battery_status || "—")) : "—")}
        ${krow("Battery temperature", btemp != null ? btemp.toFixed(1) + " °C" : "—")}
        ${krow("Thermal status", th != null ? th + " (0 = nominal)" : "—", th > 0 ? "warn" : "")}
        ${krow("Thermal zone temperatures", tempKeys.length ? tempKeys.map((k) => esc(k) + " " + esc(String(temps[k])) + " °C").join(" · ") : `<span class="mut">Not reported by the Android app sandbox</span>`)}
        ${krow("Power", y.ac_powered ? "AC powered" : y.usb_powered ? "USB powered" : "Battery only", y.ac_powered || y.usb_powered ? "ok" : "warn")}
        ${krow("Dashboard uptime", fmtDur(y.dashboard_uptime_secs))}
      </div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic neutral">${icon("info")}</div><h2>Unavailable on Android (identified)</h2></div>
      <div class="rows tight">
        ${krow("CPU package temperature", `<span class="mut">Not exposed to apps on Android 16 — battery temperature and thermal status are used instead</span>`)}
        ${krow("Load average", `<span class="mut">/proc/loadavg is not readable from the app sandbox</span>`)}
        ${krow("Per-core clocks / voltages", `<span class="mut">Not available to apps without root</span>`)}
        ${krow("Thermal zone names", tempKeys.length ? "reported" : `<span class="mut">HAL thermal dump not readable from the app sandbox</span>`)}
      </div>
      <div class="note mt8">These rows explain missing metrics rather than showing unexplained dashes. Everything shown elsewhere on this page is a real measured value or an honestly labelled estimate.</div>
    </div>
  </div>`;
  return html;
}
function systemServices() {
  const s = S.status || {};
  const n = s.node || {};
  const v = s.voter || {};
  const m = s.miner || {};
  const y = s.system || {};
  const ws = walletState();
  const cfg = (m.config && typeof m.config === "object" ? m.config : null) || {};
  const svc = (name, ic, running, pid, uptime, cls) => `<tr><td><div class="rowf">${icon(ic)}<b>${esc(name)}</b></div></td><td>${running ? `<span class="chip ok">${icon("check")}Running</span>` : `<span class="chip neutral">Stopped</span>`}</td><td class="num">${pid ? esc(String(pid)) : "—"}</td><td class="num">${uptime != null ? fmtDur(uptime) : "—"}</td></tr>`;
  let html = `<div class="card"><div class="card-h"><div class="card-ic">${icon("power")}</div><h2>Service Controls</h2></div>
    <div class="grid g2" style="gap:12px">
      <div><h3 style="font-size:13px;margin:0 0 8px">Node &amp; voter</h3><div class="rowf"><button class="btn btn-primary" onclick="ctl('start')" ${n.running ? "disabled" : ""}>${icon("play")}Start</button><button class="btn btn-ghost" onclick="ctl('restart','Restart the node and voter?')">${icon("refresh")}Restart</button><button class="btn btn-danger" onclick="ctl('stop','Stop the node and voter?', true)" ${!n.running ? "disabled" : ""}>${icon("square")}Stop</button></div><div class="note mt6">Starts or stops z0d and its voter child; the wallet and staking daemon are separate.</div></div>
      <div><h3 style="font-size:13px;margin:0 0 8px">Wallet &amp; staking</h3><div class="rowf">${ws.unlocked ? `<button class="btn btn-ghost" onclick="doLockSpending()">${icon("lock")}Lock spending${ws.staking ? " (keep staking)" : ""}</button>` : `<button class="btn btn-primary" onclick="openUnlockModal()">${icon("unlock")}Unlock wallet</button>`}${ws.staking ? `<button class="btn btn-ghost" onclick="stopDaemonFlow()">${icon("square")}Stop staking daemon</button>` : `<button class="btn btn-ghost" onclick="startDaemonFlow()" ${ws.mode !== "full" || !ws.unlocked || ws.restorePending ? "disabled" : ""}>${icon("layers")}Start staking daemon</button>`}</div>${ws.restorePending ? `<div class="note mt6"><b>Restored from backup — signing locked:</b> confirm the previous device is retired in Settings → Backup &amp; recovery first.</div>` : ""}<div class="note mt6">Restricted signing: the staking daemon never holds spending keys. Auto-lock applies to spending only.</div></div>
      <div><h3 style="font-size:13px;margin:0 0 8px">Pool miner</h3><div class="rowf"><button class="btn btn-primary" onclick="ctl('miner-start','Start the pool miner with the saved configuration?')" ${!cfg.address || m.running ? "disabled" : ""}>${icon("play")}Start miner</button><button class="btn btn-ghost" onclick="ctl('miner-restart','Restart the miner?')" ${!cfg.address ? "disabled" : ""}>${icon("refresh")}Restart</button><button class="btn btn-danger" onclick="ctl('miner-stop','Stop the miner?', true)" ${!m.running ? "disabled" : ""}>${icon("square")}Stop miner</button></div><div class="note mt6">Optional; paused automatically on thermal/battery limits. Configure on the Mining page.</div></div>
      <div><h3 style="font-size:13px;margin:0 0 8px">Dashboard</h3><div class="rows tight">${krow("Dashboard PIDs", fmtN(y.dashboard_pids))}${krow("Dashboard uptime", fmtDur(y.dashboard_uptime_secs))}${krow("Keeper watchdog", keeperStateHtml(s.keeper_alive))}${krow("App build", esc(String(s.app_version || "—")))}${nativeHas("openNodeScreen") ? `<div class="rowf mt8"><button class="btn btn-soft btn-sm" onclick="openNodeScreen()">${icon("cpu")}Open node screen</button></div>` : ""}</div></div>
    </div>
  </div>`;
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic blue">${icon("server")}</div><h2>Processes</h2></div><div class="table-wrap"><table class="tbl"><thead><tr><th>Service</th><th>State</th><th class="num">PID</th><th class="num">Uptime</th></tr></thead><tbody>
    ${svc("z0d (node)", "server", n.running, n.pid, n.uptime_secs)}
    ${svc("z0-voter", "users", v.running, v.pid, v.uptime_secs)}
    ${svc("z0-dashboard", "activity", (y.dashboard_pids || 0) > 0, null, y.dashboard_uptime_secs)}
    ${ws.daemonPaused ? `<tr><td><div class="rowf">${icon("layers")}<b>z0-wallet (staking daemon)</b></div></td><td><span class="chip warn">${icon("layers")}Paused — wallet operation in progress</span></td><td class="num">—</td><td class="num">—</td></tr>` : svc("z0-wallet (staking daemon)", "layers", ws.staking, null, ws.wl.daemon_uptime_secs)}
    ${svc("z0-wallet-rpc (hot wallet)", "wallet", ws.rpc, null, null)}
    ${m.running ? svc("z0-miner", "hammer", true, m.pid, m.uptime_secs) : `<tr><td><div class="rowf">${icon("hammer")}<b>z0-miner</b></div></td><td>${m.paused === true ? `<span class="chip warn">${icon("info")}Paused</span>` : `<span class="chip neutral">Stopped</span>`}</td><td class="num">—</td><td class="num">—</td></tr>`}
  </tbody></table></div><div class="note mt8">Process state comes from the dashboard's own /proc scan and the app's telemetry (run/manager.state). A process that exits is restarted by the Android foreground service watchdog where it owns it (z0d, dashboard, voter, miner).</div></div>`;
  return html;
}
function hlLine(text, q) {
  const e = esc(text);
  if (!q) return e;
  try {
    const re = new RegExp(q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
    return e.replace(re, (m) => `<mark>${m}</mark>`);
  } catch (err) {
    return e;
  }
}
function logLevelOf(text) {
  const l = String(text).toLowerCase();
  const errW = ["error", "fatal", "panic", "refused", "failed", "corrupt", "stalled", "rejected", "eacces", "unreachable", "no such file"];
  const warnW = ["warn", "retry", "timeout", "timed out", "low storage", "slow", "dropped"];
  if (errW.some((w) => l.includes(w))) return "err";
  if (warnW.some((w) => l.includes(w))) return "warn";
  return "";
}
function renderLogViewer() {
  const el = $("logViewer");
  if (!el) return;
  const d = S.logs.data;
  if (!d) {
    el.innerHTML = `<div class="loading"><span class="spinner"></span>Loading log…</div>`;
    return;
  }
  if (d.error) {
    el.innerHTML = `<div class="banner bad">${icon("alert")}<div class="bn-body">${esc(d.error)}</div></div>`;
    return;
  }
  const lines = d.lines || [];
  const q = S.logs.q || "";
  const body = lines.length
    ? lines.map((l) => `<div class="log-line ${logLevelOf(l.text)}"><span class="ln">${esc(String(l.n))}</span><span class="lt">${hlLine(l.text, q)}</span></div>`).join("")
    : `<div class="empty" style="margin:10px">${icon("search")}<b>No matching lines</b><span>${d.missing ? "This log file does not exist yet." : "Try a different search, level or file."}</span></div>`;
  el.innerHTML = `<div class="rowf mb8"><span class="note">${esc(String(d.name || d.file))} · ${fmtBytes(d.size)} · modified ${fmtAgo(d.mtime)} · <b>${fmtN(d.matched)}</b> match${d.matched === 1 ? "" : "es"} of ${fmtN(d.total_lines)} lines${d.truncated ? " · tail of a large file (line numbers relative to the tail)" : ""}${d.missing ? " · file not found yet" : ""}</span><span class="sp"></span>${S.logs.loading ? `<span class="spinner"></span>` : ""}</div><div class="log-view" id="logLines">${body}</div>`;
}
function systemDiagnostics() {
  const s = S.status || {};
  const d = S.logs.data || {};
  const files = d.files && d.files.length ? d.files : [
    { id: "z0d", name: "Node & voter (z0d.log)" },
    { id: "wallet-daemon", name: "Staking daemon" },
    { id: "wallet-rpc", name: "Wallet RPC server" },
    { id: "service", name: "Android service" },
    { id: "dashboard", name: "Dashboard" },
    { id: "updater", name: "Updater" },
    { id: "miner", name: "Miner" },
  ];
  let html = `<div class="card"><div class="card-h"><div class="card-ic">${icon("terminal")}</div><h2>Logs &amp; Diagnostics</h2><span class="sp"></span><button class="btn btn-ghost btn-sm" onclick="loadLogs(true)">${icon("refresh")}Refresh</button></div>
    <div class="rowf mb12">
      <select class="select" style="max-width:270px" aria-label="Log file" onchange="S.logs.file=this.value;loadLogs(true).then(()=>{renderView(true)})">${files.map((f) => `<option value="${esc(f.id)}" ${S.logs.file === f.id ? "selected" : ""}>${esc(f.name)}${f.exists === false ? " (missing)" : ""}</option>`).join("")}</select>
      <select class="select" style="max-width:150px" aria-label="Severity" onchange="S.logs.level=this.value;loadLogs(true)">${[["all", "All levels"], ["error", "Errors"], ["warn", "Warnings"], ["info", "Info"]].map(([k, l]) => `<option value="${k}" ${S.logs.level === k ? "selected" : ""}>${l}</option>`).join("")}</select>
      <input class="input" style="flex:1;min-width:160px" id="logQ" placeholder="Search log text…" aria-label="Search logs" value="${esc(S.logs.q || "")}" oninput="S.logs.q=this.value" onkeydown="if(event.key==='Enter'){loadLogs(true).then(()=>renderView(true))}">
      <button class="btn btn-blue" onclick="loadLogs(true).then(()=>renderView(true))">${icon("search")}Search</button>
    </div>
    <div id="logViewer"><div class="loading"><span class="spinner"></span>Loading log…</div></div>
    <div class="note mt8">Reads the tail of the selected log file (1.5 MB) on the tablet. Tokens, session cookies, Bearer headers and voter pairing codes are redacted before display; wallet passphrases are never written to these logs. The search is case-insensitive; severity is inferred from common keywords.</div>
  </div>`;
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic red">${icon("alert")}</div><h2>Recent Errors &amp; Warnings (z0d.log)</h2></div><pre class="code">${esc((s.error_lines || []).join("\n") || "—")}</pre></div>
    <div class="card"><div class="card-h"><div class="card-ic neutral">${icon("terminal")}</div><h2>Node &amp; Voter Log Tail</h2></div><pre class="code">${esc((s.log_tail || []).join("\n") || "—")}</pre></div>
  </div>`;
  return html;
}

/* ------------------------------------------------------------------------------------------------
   19. SETTINGS
   ------------------------------------------------------------------------------------------------ */
function viewSettings() {
  const sub = S.sub.settings || "wallet";
  const tabs = [
    ["wallet", "Wallet security", "shield"],
    ["access", "Access & security", "key"],
    ["staking", "Staking automation", "layers"],
    ["node", "Node", "server"],
    ["storage", "Storage", "drive"],
    ["mining", "Mining", "hammer"],
    ["appearance", "Appearance", "sun"],
    ["alerts", "Alerts", "bell"],
    ["updates", "Updates", "download"],
    ["backup", "Backup & recovery", "key"],
    ["advanced", "Advanced", "terminal"],
    ["performance", "Performance", "activity"],
    ["about", "About", "user"],
  ];
  let body = "";
  if (sub === "staking") body = settingsStaking();
  else if (sub === "access") body = settingsAccess();
  else if (sub === "node") body = settingsNode();
  else if (sub === "storage") body = settingsStorage();
  else if (sub === "mining") body = settingsMining();
  else if (sub === "appearance") body = settingsAppearance();
  else if (sub === "alerts") body = settingsAlerts();
  else if (sub === "updates") body = settingsUpdates();
  else if (sub === "backup") body = settingsBackup();
  else if (sub === "advanced") body = settingsAdvanced();
  else if (sub === "performance") body = settingsPerformance();
  else if (sub === "about") body = settingsAbout();
  else body = settingsWallet();
  return pageHead("Settings", "Wallet security, dashboard access, staking automation, node, storage, mining, appearance, alerts, updates, backup, advanced options, performance profiles and about the developer.", "") + subtabsHtml(tabs, sub, { nav: "settings" }) + body;
}
function settingsWallet() {
  const ws = walletState();
  const wl = ws.wl;
  const mode = ws.mode;
  const fresh = num(wl.fresh_secs_left, 0);
  let html = `<div class="card"><div class="card-h"><div class="card-ic">${icon("wallet")}</div><h2>Wallet Mode</h2></div>
    <button type="button" class="opt ${mode === "voting-only" ? "on" : ""}" role="radio" aria-checked="${!!(mode === "voting-only")}" onclick="setMode('voting-only')"><b>Voting-only <span class="mut" style="font-weight:400">· default and safest</span></b><span>The node and finality voter run with their own voter key; no wallet on this tablet, no spending keys. Pair a wallet from the PC if you want it to vote with bond keys.</span></button>
    <button type="button" class="opt ${mode === "full" ? "on" : ""}" role="radio" aria-checked="${!!(mode === "full")}" onclick="setMode('full')"><b>Full local wallet</b><span>The encrypted official wallet file lives on the tablet. Create or import a wallet, send Z0, stake, claim rewards and run the staking daemon (restricted signing).</span></button>
    <button type="button" class="opt ${mode === "external" ? "on" : ""}" role="radio" aria-checked="${!!(mode === "external")}" onclick="setMode('external')"><b>External wallet signing (watch-only)</b><span>Import a view key exported from your signing wallet. Balances and history on the tablet; every signing operation stays on the PC.</span></button>
    <div class="note mt8">Switching mode locks the wallet and stops the wallet session and staking daemon first. The encrypted wallet file is left in place.</div>
  </div>`;
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("clock")}</div><h2>Automatic Wallet Lock</h2></div>
      <div class="note">The unlocked spending session locks itself after this many minutes without wallet activity (0 = never, max 240; default 15). Auto-lock now applies <b>even while the staking daemon runs</b>: it locks only the spending session (hot wallet + passphrase) and leaves the restricted attestation daemon running.</div>
      <div class="rowf mt12"><input id="st.lockmin" class="input" style="max-width:120px" inputmode="numeric" oninput="S.forms['st.lockmin']=this.value" value="${esc(String(formOr("st.lockmin", wl.lock_minutes != null ? wl.lock_minutes : 15)))}"><button class="btn btn-primary" onclick="saveLockMinutes()">${icon("check")}Save</button><span class="note">minutes</span></div>
      <div class="rows tight mt12">${krow("Spending session", ws.unlocked ? `<span class="ok">unlocked</span> · idle ${fmtDur(wl.idle_secs)}` : `<span class="mut">locked</span>`)}${krow("Staking daemon", ws.daemonPaused ? `<span class="warn">Paused — wallet operation in progress</span>` : ws.staking ? `<span class="ok">running</span> · ${fmtDur(wl.daemon_uptime_secs)}` : `<span class="mut">stopped</span>`)}</div>
      <div class="rowf mt12">${ws.unlocked ? `<button class="btn btn-ghost" onclick="doLockSpending()">${icon("lock")}Lock spending now${ws.staking ? " (keep staking)" : ""}</button>` : `<button class="btn btn-primary" onclick="openUnlockModal()">${icon("unlock")}Unlock wallet</button>`}</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic violet">${icon("shield")}</div><h2>Fresh Authentication</h2></div>
      <div class="note">Sensitive actions require the wallet passphrase to be confirmed again within the last 2 minutes (unlocking counts as a confirmation):</div>
      <ul style="margin:8px 0 8px 18px;padding:0;line-height:1.6;font-size:12.5px;color:var(--fg-2)"><li>sending a payment (after the dry-run preview)</li><li>staking, unbonding, withdrawing, claiming rewards</li><li>exporting the backup / recovery phrase / view key</li><li>pairing, unpairing or importing voter keys</li><li>starting the staking daemon</li></ul>
      <div class="rowf">${krow("Confirmation window", fresh > 1 ? `<span class="ok">active · ${Math.ceil(fresh)}s left</span>` : `<span class="mut">not confirmed</span>`)}</div>
      ${ws.unlocked ? `<div class="rowf mt8"><button class="btn btn-soft btn-sm" onclick="reauth('Confirm your passphrase now.').then(ok=>{if(ok){toast('Passphrase confirmed','ok');renderView(true)}})">${icon("shield-plain")}Confirm passphrase now</button></div>` : `<div class="note mt8">Unlock the wallet to use fresh authentication.</div>`}
    </div>
  </div>`;
  html += `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("shield")}</div><h2>Device Lock &amp; Saved Passphrase</h2></div>${nativeHas("sealPassphrase")
    ? `<div class="note">${esc(vaultCardNoteHtml())}</div><div class="rows tight mt8">${krow("Device screen lock", nativeDeviceSecure() ? `<span class="ok">set</span>` : `<span class="warn">not set — set one in Android Settings to enable this</span>`)}${krow("Saved passphrase", vaultSavedRowHtml())}</div>${nativeSealed() ? `<div class="rowf mt12"><button class="btn btn-ghost" onclick="forgetSealed()">${icon("trash")}Forget saved passphrase</button></div>` : ""}`
    : `<div class="note">Available in the Gabara Z0 Node Android app: the passphrase can be saved sealed by an Android Keystore key bound to the device lock; saving asks for the device lock once and unsealing always requires confirming the device lock in the app right before it. In a browser the passphrase is only ever held in the dashboard's memory while unlocked.</div>`}</div>`;
  // v3.2.0: read-only live balances while the spending session stays locked (optional endpoint).
  html += liveBalancesCardHtml();
  return html;
}
function settingsStaking() {
  const ws = walletState();
  return `<div class="card"><div class="card-h"><div class="card-ic">${icon("layers")}</div><h2>Staking Automation (explicit opt-in)</h2><span class="sp"></span>${daemonChip()}</div>
    <div class="note">Automatic attestations are <b>opt-in</b>: the official <code>z0-wallet staking-daemon</code> only starts when you confirm it from Staking &amp; Voting (or here). It signs attestations and claims for active bonds while this device is online and the daemon runs.</div>
    <div class="rows tight mt12">${krow("Daemon", ws.staking ? `<span class="ok">running</span> · ${fmtDur(ws.wl.daemon_uptime_secs)}` : `<span class="mut">stopped</span>`)}${krow("Signing scope", "restricted staking key only — attest and claim, not spend")}${krow("Spending while daemon runs", ws.staking && !ws.unlocked ? `<span class="chip blue">${icon("lock")}locked (passphrase wiped)</span>` : ws.unlocked ? "unlocked (you unlocked the spending session)" : "locked")}${krow("Idle auto-lock", ws.wl.lock_minutes ? ws.wl.lock_minutes + " min · applies to the spending session only" : "off")}</div>
    <div class="rowf mt12"><button class="btn btn-primary" onclick="startDaemonFlow()" ${ws.staking || ws.starting || ws.mode !== "full" || !ws.unlocked || ws.busy || ws.restorePending ? "disabled" : ""}>${icon("play")}Start automatic attestations</button><button class="btn btn-ghost" onclick="stopDaemonFlow()" ${!ws.staking ? "disabled" : ""}>${icon("square")}Stop daemon</button><button class="btn btn-ghost" onclick="openTab('staking','overview')">${icon("layers")}Open Staking &amp; Voting</button></div>
    ${ws.restorePending ? `<div class="note mt8"><b>Restored from backup — signing locked:</b> confirm the previous device is retired in Settings → Backup &amp; recovery before starting automatic attestations.</div>` : ""}
    <div class="banner warn mt12">${icon("alert")}<div class="bn-body"><b>Never run the same staking keys on two machines.</b> Keep the PC wallet closed while the tablet daemon runs: two signers can sign different checkpoints for the same epoch and the bond is forfeited.</div></div>
  </div>` + autoStakeSettingsCardHtml();
}
function settingsNode() {
  const s = S.status || {};
  const n = s.node || {};
  const v = s.voter || {};
  return `<div class="split"><div class="card"><div class="card-h"><div class="card-ic">${icon("power")}</div><h2>Node Configuration &amp; Controls</h2></div>
    <div class="rows tight">${krow("Network", esc(String(n.network || "—")))}${krow("Node version", esc(String(n.version || "—")))}${krow("Mode", "mainnet full node (z0d) with loopback voter")}${krow("Voter endpoint", `<span class="mono tiny">127.0.0.1:39771</span> (or <code>run/voter.addr</code>)`)}${krow("Chain data", "<code>files/z0/data/</code> (blocks.z0, statements, checkpoint)")}${krow("z0d config file", "data/z0d.json — the Gabara Storage Saver ON/OFF switch (Settings → Storage or Node & Storage → Storage) writes only the three Storage Saver keys; other keys are preserved")}</div>
    <div class="rowf mt12"><button class="btn btn-primary" onclick="ctl('start')" ${n.running ? "disabled" : ""}>${icon("play")}Start node</button><button class="btn btn-ghost" onclick="ctl('restart','Restart the node and voter?')">${icon("refresh")}Restart</button><button class="btn btn-danger" onclick="ctl('stop','Stop the node and voter?', true)" ${!n.running ? "disabled" : ""}>${icon("square")}Stop</button></div>
    <div class="note mt8">Node configuration is intentionally minimal in the dashboard: consensus, data directory and pruning knobs are set by the official z0d binary and its data directory. The dashboard never edits the chain database.</div>
  </div>
  <div class="card"><div class="card-h"><div class="card-ic blue">${icon("users")}</div><h2>Voter</h2></div>
    <div class="rows tight">${krow("Process", v.running ? `<span class="ok">running · pid ${esc(String(v.pid || ""))}</span>` : `<span class="bad">not running</span>`)}${krow("Key", v.key_exists ? "present (existing identity preserved)" : "not created")}${krow("Journal", v.initialized ? "present" : "not initialised")}${krow("Voter fingerprint", `<span class="mono tiny">from data/voter/voter.json</span>`)}</div>
    <div class="note mt8">The voter's key and journal are preserved across updates and restarts. Starting/stopping is done with the node (the voter is a child of z0d).</div>
  </div></div>`;
}
function settingsStorage() {
  const s = S.status || {};
  const st = s.storage || {};
  const y = s.system || {};
  const z = storageStats(st, y);
  const info = saverInfo(st, s);
  const fv = saverForecastView(st, s);
  const ca = saverCacheInfo(st, fv ? fv.fc : null);
  return `${saverSwitchHtml(st, s)}${saverProfilesHtml(st, s)}<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("drive")}</div><h2>Storage Settings &amp; Estimator</h2></div>
    <div class="rows tight">
      ${krow(STORAGE_SAVER_NAME, `<span class="chip ${fcChipCls(info.tone)}"><span class="sv-dot" data-saver-dot="${esc(info.state)}">${info.dot}</span> ${esc(info.label)}</span>${fv ? ` — <span data-saver-summary>${esc(fv.label)}</span>` : ""}`)}
      ${krow("Storage Saver profile", saverProfileRowHtml(info))}
      ${krow("Time to the stop reserve", fv ? `<span data-saver-headline>${esc(fv.timeText)}</span> — ${esc(fv.timeSub)}` : "Forecast unavailable — no forecast reported by the dashboard")}
      ${krow("Statements cache", esc(ca.text) + " — " + esc(ca.sub))}
      ${krow("Low-storage stop threshold", z.stopThresholdB != null ? fmtBytes(z.stopThresholdB) : "—")}
      ${krow("Warning tier", z.warnTier ? `<span class="warn">${esc(String(z.warnTier))}</span>` : "none")}
      ${krow("Low-storage stop active", z.lowStop ? `<span class="bad">yes</span>` : "no")}
    </div>
    <div class="note mt8">Storage Saver keeps full proofs for the chosen retention window; the forecast, eligibility, fill plan and post-fill measurement are on the Storage Saver card. Low-storage protection warns at 30 / 20 / 10 / 5 GiB, stops the node gracefully below the configured stop reserve and resumes above the resume threshold.</div>
    <div class="rowf mt12"><button class="btn btn-soft" onclick="openTab('node','storage')">${icon("drive")}Storage details &amp; history</button><button class="btn btn-ghost" onclick="openTab('node','pruning')">${icon("filter")}Gabara Storage Saver</button></div>
    ${saverForecastV2Html(st)}
  </div>`;
}
function settingsMining() {
  const s = S.status || {};
  const m = s.miner || {};
  const cfg = (m.config && typeof m.config === "object" ? m.config : null) || {};
  const enabled = minerIsEnabled(m);
  const paused = enabled && !m.running && m.paused === true;
  const stateTxt = m.running ? "Running" : paused ? "Enabled — paused" : enabled ? "Enabled — starting" : "Stopped";
  const stateChip = m.running ? "ok" : enabled ? "warn" : "neutral";
  const pending = m.running === true && m.pending_restart === true ? `<div class="banner warn mt8" data-miner-pending>${icon("refresh")}<div class="bn-body">Saved settings are pending — press <b>Restart</b> on the Mining page to apply the new reward address, pool site, rig or CPU threads. Temperature limit and charging-only apply immediately.</div></div>` : "";
  const limit = minerLimit(m, cfg);
  const eff = m.effective_workers != null ? m.effective_workers : (cfg.cpu_workers != null ? cfg.cpu_workers : 1);
  return `<div class="card"><div class="card-h"><div class="card-ic">${icon("hammer")}</div><h2>Mining Settings</h2><span class="sp"></span><span class="chip ${stateChip}">${stateTxt}</span></div>
    <div class="rows tight">${krow("Enabled", enabled ? `mining is enabled (run/miner.want)${paused ? ` — paused (${esc(minerReasonLabel(m.paused_reason))})` : m.running ? " · running" : ""} — press <b>Stop miner</b> on the Mining page to disable it` : "off by default — press Start on the Mining page; mining stays enabled until you press Stop miner (a guard pause resumes automatically) and a stopped miner never restarts by itself")}${krow("Pool site", cfg.pool_site ? esc(String(cfg.pool_site)) : "https://pool.z0.network (default)")}${krow("CPU threads", `${esc(String(eff))} effective${m.perf_cap != null ? ` — capped by performance profile ${esc(String(m.perf_profile || ""))} from ${esc(String(cfg.cpu_workers != null ? cfg.cpu_workers : 1))} configured` : (cfg.cpu_workers != null ? ` (configured ${esc(String(cfg.cpu_workers))})` : "")}`)}${krow("Battery temperature limit", esc(String(limit)) + " °C effective (hard ceiling 45 °C)")}${krow("Charging only", cfg.charging_only === false ? "no" : "yes")}${krow("Thermal guard", "auto-pause at Android thermal status ≥ 3; telemetry is sampled every 30 s")}</div>
    ${pending}
    <div class="rowf mt12"><button class="btn btn-primary" onclick="openTab('mining')">${icon("hammer")}Open Mining</button></div>
  </div>`;
}
function settingsAppearance() {
  const t = S.prefs.theme;
  return `<div class="split"><div class="card"><div class="card-h"><div class="card-ic">${icon("sun")}</div><h2>Appearance</h2></div>
    <div class="note">Dark is the default. Eclipse, Nineveh and Kyoto are optional illustrated themes with their own locally drawn artwork; Dark and Light stay classic. The choice is saved on this device in the dashboard's existing preferences cookie, not on any server, and older app builds fall back to Dark for a custom theme name. The top-bar sun/moon button switches between the base Light and Dark themes.</div>
    ${GabaraLooks.choices(t)}
    <div class="rows tight mt12">${krow("Sidebar (desktop)", `<button class="btn btn-ghost btn-sm" onclick="toggleSidebar();renderView(true)">${S.prefs.collapsed ? "Expand sidebar" : "Collapse sidebar"}</button>`)}${krow("Motion", "Animations are short and light; the system 'reduce motion' setting is respected automatically.")}${krow("Assets", "All icons, theme artwork, styles and charts are bundled locally — no CDN, no external fonts, no internet requests.")}</div>
  </div>
  <div class="card"><div class="card-h"><div class="card-ic blue">${icon("eye")}</div><h2>Layout</h2></div><div class="rows tight">${krow("Desktop", "Fixed sidebar (collapsible to an icon rail) + top status bar")}${krow("Tablet", "Sidebar or bottom navigation depending on width; touch targets at least 40 px (primary actions 50–52 px)")}${krow("Phone", "Bottom navigation with all eight sections; single-column cards")}${krow("Accessibility", "WCAG AA text contrast in all five themes (Dark, Light, Eclipse, Nineveh and Kyoto), visible focus rings, native toggle buttons with aria-pressed for the theme picker, radio-card option controls for wallet mode, performance and wizard choices, ARIA labels on icon buttons, aria-current on the active navigation item")}</div></div></div>`;
}
function settingsAlerts() {
  const a = S.prefs.alerts || {};
  const rowT = (k, label, sub) => `<div class="lrow"><div class="lr-ic neutral">${icon("bell")}</div><div class="lr-main"><div class="lr-t">${esc(label)}</div><div class="lr-s">${esc(sub)}</div></div><div class="lr-right"><button class="switch ${a[k] ? "on" : ""}" role="switch" aria-checked="${!!a[k]}" aria-label="${esc(label)}" onclick="toggleAlert('${k}')"></button></div></div>`;
  return `<div class="card"><div class="card-h"><div class="card-ic">${icon("bell")}</div><h2>Notifications &amp; In-app Alerts</h2></div>
    <div class="note">The dashboard raises in-app toast alerts when a state changes while it is open. These preferences are stored on this device only. Device-level notifications are the Android service's persistent status notification (managed by Android).</div>
    <div class="list mt12">${rowT("storage", "Storage warnings", "Warning tier reached, under 3 days left, or the low-storage stop activates")}${rowT("offline", "Node or voter offline", "Node stops, RPC stops answering, or the voter exits")}${rowT("daemon", "Staking daemon stopped", "Automatic attestations stop (offline epoch — no reward)")}</div>
  </div>` + walletAlertsCardHtml();
}
function settingsUpdates() {
  const s = S.status || {};
  const u = s.updates || null;
  const items = (u && u.items) || [];
  const available = items.filter((i) => i.update_available === true).length;
  const upRows = u && Array.isArray(u.items)
    ? `<div class="table-wrap mt8"><table class="tbl"><thead><tr><th>Official repository</th><th>Installed</th><th>Latest</th><th>Status</th></tr></thead><tbody>${u.items.map((it) => `<tr><td>${esc(String(it.repo || "—"))}</td><td>${esc(String(it.installed || "?"))}</td><td>${esc(String(it.latest == null ? "—" : it.latest))}</td><td>${it.update_available === true ? `<span class="chip warn">Update available</span>` : it.update_available === false ? `<span class="chip ok">Up to date</span>` : `<span class="chip neutral">—</span>`}</td></tr>`).join("")}</tbody></table></div>${u.error ? `<div class="banner bad mt8">${icon("alert")}<div class="bn-body">${esc(String(u.error))}</div></div>` : ""}<div class="note mt8">Checked ${esc(fmtDateTime(u.checked_at))} by z0-updater (every 6 hours). Official releases ship x86_64 binaries; a newer tag is rebuilt for Android on a PC.</div>`
    : `<div class="note mt8">z0-updater runs within 2 minutes of the service starting and every 6 hours.</div>`;
  return appUpdateCard() + `<div class="card mt16"><div class="card-h"><div class="card-ic">${icon("layers")}</div><h2>Official z0 Upstream Releases</h2><span class="sp"></span><span class="chip neutral">Separate from app updates</span></div>
    <div class="rows tight">${krow("Embedded core (z0d)", esc(String(s.core_version || "—")) + (s.core_running_version ? " · running " + esc(String(s.core_running_version)) : ""))}${krow("Upstream z0", esc(String(s.upstream_z0_version || "—")))}${krow("Repositories with updates", u ? String(available) : "—")}${krow("Last upstream check", u && u.checked_at ? esc(fmtDateTime(u.checked_at)) : "not yet")}</div>
    ${upRows}
    <div class="rowf mt12"><button class="btn btn-ghost" onclick="openTab('node','updates')">${icon("download")}Open upstream releases</button></div>
    <div class="note mt8">These are the official z0 node, wallet and miner releases the bundled ARM64 binaries are built from. They are never installed as app updates.</div>
  </div>`;
}

/* ---- Phase 22: Gabara App Updates card (shared by Settings → Updates and Node → Updates) ---- */
/* WP4 F100 review: a verified update already on this device (S.appUpdateDl.done) stays
   installable even when no current report offers it (report missing / failed check / cannot
   compare versions): the native side re-verifies the stored APK (SHA-256, package, newer
   versionCode, signing identity) on install, so a failed check must not hide or destroy it. */
function appUpdateVerifiedBlock(dl, wBlock) {
  if (!dl || dl.kind !== "update" || !dl.done) return "";
  let out = `<div class="banner ok mt8">${icon("check-circle")}<div class="bn-body">${esc(String(dl.msg || "Update downloaded and verified"))}</div></div>`;
  if (!nativeHas("downloadAppUpdate")) return out;
  const jsq = (v) => esc(JSON.stringify(String(v == null ? "" : v)));
  const hasDl = !!(dl.apk_url && dl.sha_url && dl.apk_name);
  out += `<div class="rowf mt8">`;
  if (hasDl) out += `<button class="btn btn-primary" onclick="downloadAppUpdate(${jsq(dl.apk_url)}, ${jsq(dl.sha_url)}, ${jsq(dl.apk_name)})">${icon("download")}Download again</button>`;
  out += `<button class="btn btn-blue" onclick="installAppUpdate()" ${wBlock ? "disabled" : ""}>${icon("check-circle")}Install update</button></div>`;
  if (wBlock) out += `<div class="banner warn mt8">${icon("alert")}<div class="bn-body">${esc(wBlock)}</div></div>`;
  const dNotice = updateDaemonNotice();
  if (dNotice) out += `<div class="banner warn mt8" id="appUpdateDaemonNotice">${icon("alert")}<div class="bn-body">${esc(dNotice)}</div></div>`;
  return out;
}
function appUpdateCard() {
  const au = S.appUpdate;
  const rep = au && au.report && typeof au.report === "object" ? au.report : null;
  const configured = !!(au && au.configured);
  const busy = !!S.appUpdateBusy;
  const auto = au ? au.auto !== false : true;
  const current = (S.status && S.status.app_version) || "—";
  // F098: a report that could not compare versions (update_available === null) is a warning,
  // never "Up to date" / "Configured"; a failed check gets its own header chip.
  const cmpNull = !!(rep && rep.ok !== false && rep.update_available === null);
  let chip = `<span class="chip neutral">Update source not configured</span>`;
  if (configured) {
    if (rep && rep.ok === false) chip = `<span class="chip bad">Check failed</span>`;
    else if (rep && rep.update_available === true) chip = `<span class="chip warn">Update available</span>`;
    else if (cmpNull) chip = `<span class="chip warn">Cannot compare versions</span>`;
    else chip = `<span class="chip ok">Configured</span>`;
  }
  let body = "";
  if (!au) {
    body = `<div class="loading"><span class="spinner"></span>Loading update state…</div>`;
  } else if (!configured) {
    body = `<div class="rows tight">${krow("Installed application", esc(String(current)))}${krow("Update source", `<span class="warn">Update source not configured</span>`)}${krow("Automatic checks", auto ? "on (nothing is checked until a source is configured)" : "off")}</div>
      <div class="banner info mt12">${icon("info")}<div class="bn-body"><b>Update source not configured.</b> Gabara app updates are separate from official z0 upstream releases. Enter <span class="mono tiny">gabara88/gabara-z0-android</span> (the default) or another GitHub Releases repository below — until then no update check is made and nothing is downloaded.</div></div>`;
  } else {
    const rows = [krow("Installed application", esc(String(current))), krow("Update source", `<span class="mono tiny">${esc(String(au.source || ""))}</span>`)];
    if (rep && rep.checked_at) rows.push(krow("Last checked", esc(fmtDateTime(rep.checked_at)) + (rep.ok === false ? ` · <span class="bad">check failed</span>` : "")));
    // WP4 F144: Android's install result (UpdateInstallReceiver → run/app-update-install.json).
    // A cancelled or failed install shows a red banner with the reason; success and the
    // in-progress "pending" state show nothing. Cleared by a new check or a new install.
    const inst = au.install && typeof au.install === "object" ? au.install : null;
    if (inst && inst.ok === false && inst.status_name !== "pending" && inst.status !== -1) {
      const instText = inst.text || ("The update was not installed (" + String(inst.status_name || ("status " + String(inst.status))) + ")." + (inst.message ? " " + String(inst.message) : ""));
      body += `<div class="banner bad mt8" id="appUpdateInstallOutcome">${icon("alert")}<div class="bn-body"><b>Update not installed.</b> ${esc(String(instText))} Download and verify the update again, then tap Install update to retry.</div></div>`;
    }
    const verifiedNow = S.appUpdateDl && S.appUpdateDl.kind === "update" ? S.appUpdateDl : null;
    if (rep && rep.ok === false) {
      body += `<div class="banner bad mt8">${icon("alert")}<div class="bn-body">${esc(String(rep.error || "Update check failed"))}</div></div>`;
      body += `<div class="rows tight mt8">${rows.join("")}</div>`;
      body += appUpdateVerifiedBlock(verifiedNow, updateInstallBlockReason());
    } else if (cmpNull) {
      const rel = rep.release && typeof rep.release === "object" ? rep.release : null;
      const tag = rep.tag != null && String(rep.tag) !== "" ? String(rep.tag)
                : (Array.isArray(rep.ignored_tags) && rep.ignored_tags.length ? rep.ignored_tags.map(String).join(", ") : "");
      const cur = rep.current != null && String(rep.current) !== "" ? String(rep.current) : "";
      body += `<div class="banner warn mt8">${icon("alert")}<div class="bn-body"><b>Cannot compare versions.</b> ${esc(appUpdateCompareMessage(rep))} The update check did not confirm that this app is up to date.</div></div>`;
      body += `<div class="rows tight mt8">${rows.join("")}${krow("Installed version (from run/app-version)", cur ? `<span class="mono">${esc(cur)}</span>` : `<span class="warn">could not be read</span>`)}${tag ? krow("Release tag", `<span class="mono">${esc(tag)}</span>`) : ""}${rep.latest ? krow("Latest available version", esc(String(rep.latest)) + (rel && rel.prerelease ? ` <span class="chip warn">pre-release</span>` : "")) : ""}${krow("Status", `<span class="chip warn">${icon("alert", "sm")}Cannot compare versions</span>`)}</div>`;
      if (rel) {
        const notes = String(rel.notes || "").trim();
        body += `<div class="mt12"><div class="don-label">Release notes${rel.name ? " — " + esc(String(rel.name)) : ""}</div><pre class="code update-notes">${esc(notes || "No release notes were published with this release.")}</pre></div>`;
      }
      body += appUpdateVerifiedBlock(verifiedNow, updateInstallBlockReason());
    } else if (rep && rep.latest) {
      const upd = rep.update_available === true;
      const rel = rep.release && typeof rep.release === "object" ? rep.release : null;
      body += `<div class="rows tight mt8">${rows.join("")}${krow("Latest available version", esc(String(rep.latest)) + (rep.tag && String(rep.tag) !== String(rep.latest) ? ` <span class="mut">(${esc(String(rep.tag))})</span>` : "") + (rel && rel.prerelease ? ` <span class="chip warn">pre-release</span>` : ""))}${krow("Status", upd ? `<span class="chip warn">Update available</span>` : rep.prerelease_only === true ? `<span class="chip neutral">Pre-release only — not offered to stable installs</span>` : `<span class="chip ok">${icon("check", "sm")}Up to date</span>`)}</div>`;
      if (rel) {
        const notes = String(rel.notes || "").trim();
        body += `<div class="mt12"><div class="don-label">Release notes${rel.name ? " — " + esc(String(rel.name)) : ""}</div><pre class="code update-notes">${esc(notes || "No release notes were published with this release.")}</pre></div>`;
      }
      if (upd) {
        const apk = rep.apk && typeof rep.apk === "object" ? rep.apk : null;
        const sum = rep.checksum && typeof rep.checksum === "object" ? rep.checksum : null;
        if (!apk) body += `<div class="banner warn mt12">${icon("alert")}<div class="bn-body">This release has no <code>.apk</code> asset, so it cannot be installed from here.</div></div>`;
        else if (!sum || !sum.url) body += `<div class="banner warn mt12">${icon("alert")}<div class="bn-body">This release has no SHA-256 checksum asset (<code>${esc(String(apk.name))}.sha256</code> or <code>SHA256SUMS</code>). The app refuses to install an update it cannot verify.</div></div>`;
        else {
          const sizeTxt = apk.size != null ? esc(fmtBytes(num(apk.size))) : "—";
          body += `<div class="rows tight mt12">${krow("Update package", `<span class="mono tiny">${esc(String(apk.name || ""))}</span>`)}${krow("Download size", sizeTxt)}${krow("Checksum asset", `<span class="mono tiny">${esc(String(sum.name || ""))}</span>`)}${krow("Verification before install", "SHA-256 checksum, package name (com.gabara.z0node), strictly newer versionCode and signing identity")}</div>`;
          if (nativeHas("downloadAppUpdate")) {
            const dl = S.appUpdateDl && S.appUpdateDl.kind === "update" ? S.appUpdateDl : null;
            if (dl && dl.stage === "error") body += `<div class="banner bad mt8">${icon("alert")}<div class="bn-body">${esc(String(dl.msg || "Download failed"))}</div></div>`;
            else if (dl && dl.done) body += `<div class="banner ok mt8">${icon("check-circle")}<div class="bn-body">${esc(String(dl.msg || "Update downloaded and verified"))}</div></div>`;
            else if (dl && dl.busy) body += `<div class="banner info mt8">${icon("download")}<div class="bn-body">${esc(String(dl.msg || "Downloading…"))}${dl.pct ? " " + esc(String(dl.pct)) + "%" : ""}</div></div>`;
            const jsq = (v) => esc(JSON.stringify(String(v == null ? "" : v)));
            const wBlock = updateInstallBlockReason();
            body += `<div class="rowf mt8"><button class="btn btn-primary" onclick="downloadAppUpdate(${jsq(apk.url)}, ${jsq(sum.url)}, ${jsq(apk.name)})" ${dl && dl.busy ? "disabled" : ""}>${icon("download")}${dl && dl.done ? "Download again" : "Download & verify update"}</button><button class="btn btn-blue" onclick="installAppUpdate()" ${dl && dl.done && !wBlock ? "" : "disabled"}>${icon("check-circle")}Install update</button></div>`;
            body += `<div class="note mt8">Installing asks you to confirm and then asks Android to confirm the update. Your wallet, voter key and voting journal, chain data, settings, Storage Saver settings and access token are preserved. The app restarts and the wallet locks until you unlock it again. Equal or older versions and differently signed builds are refused.</div>`;
            if (wBlock) body += `<div class="banner warn mt8">${icon("alert")}<div class="bn-body">${esc(wBlock)}</div></div>`;
            // WP4 F142: a running/starting staking daemon does not block the install, but the
            // owner is warned that automatic attestations stop and must be restarted manually.
            const dNotice = updateDaemonNotice();
            if (dNotice) body += `<div class="banner warn mt8" id="appUpdateDaemonNotice">${icon("alert")}<div class="bn-body">${esc(dNotice)}</div></div>`;
          } else {
            body += `<div class="note mt8">Downloading and installing the update is done inside the Gabara Z0 Node app on the device; a browser shows the release information only.</div>`;
          }
        }
      }
    } else {
      body += `<div class="rows tight mt8">${rows.join("")}${krow("Latest available version", `<span class="mut">not checked yet</span>`)}</div>`;
      body += appUpdateVerifiedBlock(verifiedNow, updateInstallBlockReason());
    }
    body += `<div class="rowf mt12"><button class="btn btn-primary" onclick="checkAppUpdate()" ${busy ? "disabled" : ""}>${icon("refresh")}${busy ? "Checking…" : "Check for Updates"}</button><button class="btn btn-ghost" onclick="toggleAutoUpdate()">${icon(auto ? "check-circle" : "x")}Automatic checks: ${auto ? "on" : "off"}</button></div>`;
  }
  const srcInput = `<div class="field mt12"><label for="upd.src">Update repository (GitHub Releases) — <span class="mut">owner/repo or https://github.com/owner/repo</span></label><div class="rowf"><input id="upd.src" class="input mono" placeholder="https://github.com/OWNER/REPO" value="${esc(String(formOr("upd.src", (au && au.source) || "")))}" oninput="S.forms['upd.src']=this.value"><button class="btn btn-soft" onclick="saveUpdateSource()">${icon("check")}Save</button>${configured ? `<button class="btn btn-ghost" onclick="S.forms['upd.src']='';saveUpdateSource()">${icon("trash")}Clear</button>` : ""}</div></div>`;
  return `<div class="card" id="appUpdateCard"><div class="card-h"><div class="card-ic blue">${icon("download")}</div><h2>Gabara App Updates</h2><span class="sp"></span>${chip}</div>
    ${body}
    ${srcInput}
    <div class="note mt8">Gabara app updates come only from the configured GitHub Releases repository (by default <span class="mono tiny">gabara88/gabara-z0-android</span>) and stay separate from official z0 upstream releases. The dashboard never updates itself: Android asks you to approve every install, and the APK is verified (SHA-256, package name, strictly newer versionCode, signing identity) first.</div>
  </div>`;
}

/* ---- Phase 22: Settings → Access & security (dashboard token, device lock, stop all services) ---- */
function tokenBlock(compact) {
  const bits = S.sec.bits != null ? S.sec.bits : num(S.status && S.status.auth_bits);
  const shown = S.sec.shown && S.sec.token;
  const tokenView = shown
    ? `<div class="don-addr token-box" title="Click to copy" onclick="copyAccessToken()"><span class="a">${esc(S.sec.token)}</span></div>`
    : `<div class="don-addr token-box masked" aria-label="Token hidden"><span class="a">${"•".repeat(32)}${bits ? " · " + bits + "-bit token" : ""}</span></div>`;
  return `<div class="rows tight">
      ${krow("Token strength", bits != null ? (bits >= 256 ? `<span class="ok">${bits}-bit</span> (64 hex characters, generated from /dev/urandom)` : `<span class="warn">${bits}-bit (legacy installation token)</span> — regenerate to upgrade to 256-bit`) : "—")}
      ${krow("Storage", "App-private <code>files/z0/run/dashboard-token</code> (mode 0600); preserved across restarts and app updates; never included in builds, logs, URLs or backups sent off the device")}
      ${krow("Access scope", "Loopback only (<code>127.0.0.1:8080</code>). Separate from wallet authentication: regenerating the token never touches wallet keys, bonds or voter files")}
    </div>
    ${tokenView}
    <div class="rowf mt12">
      <button class="btn btn-soft" id="tokShow" onclick="toggleTokenShow()">${icon(shown ? "eye-off" : "eye")}${shown ? "Hide token" : "Show token"}</button>
      <button class="btn btn-soft" id="tokCopy" onclick="copyAccessToken()">${icon("copy")}Copy token</button>
      <button class="btn btn-danger" id="tokRegen" onclick="regenerateAccessToken()">${icon("refresh")}Regenerate token</button>
      ${compact ? "" : `<button class="btn btn-ghost" id="tokRecover" onclick="recoverTokenWithDevice()" ${nativeHas("recoverToken") ? "" : "disabled title=\"Available inside the Gabara Z0 Node app\""}>${icon("shield")}Forgot access token? Recover with device lock</button>`}
    </div>
    <div class="note mt8"><b>Forgot access token?</b> On the sign-in screen, tap “Forgot access token?” — inside the Gabara Z0 Node app it asks for your device PIN, password or biometric (offline) and signs you in again without typing the token. The token is remembered on this device, so you do not need to enter it every time the app opens.</div>`;
}
function settingsAccess() {
  const lock = S.appLock && S.appLock.lock_on_screen_off === false ? false : true;
  const p = S.perm;
  const ds = p && typeof p === "object" ? p.device_secure === true : null;
  const s = S.status || {};
  return `<div class="grid g2">
    <div class="card" id="cardToken"><div class="card-h"><div class="card-ic">${icon("key")}</div><h2>Dashboard Access Token</h2><span class="sp"></span><span class="chip ok">${icon("lock", "sm")}Loopback only</span></div>
      ${tokenBlock(false)}
    </div>
    <div class="card" id="cardLock"><div class="card-h"><div class="card-ic blue">${icon("lock")}</div><h2>Device Lock Protection</h2></div>
      <div class="lrow wrap"><div class="lr-ic neutral">${icon("lock")}</div><div class="lr-main"><div class="lr-t">Lock the dashboard when the device locks or the app is left</div><div class="lr-s">Screen off, device locked, or the app is left (Home / Recents / another app): the dashboard is covered and its rendering and polling pause; unlock with your device lock. Returning from any app-launched system prompt (file picker, screen-lock confirmation, Settings or permission dialog) asks for your device lock again — a successful screen-lock confirmation for a sensitive action counts as that authentication. Your own screens (Node screen, QR scanner) return without an extra lock. Node, staking, voting and mining keep running in the background service. Turning this switch off disables all of this.</div></div><div class="lr-right"><button class="switch ${lock ? "on" : ""}" role="switch" aria-checked="${lock}" aria-label="Lock dashboard when the device locks or the app is left" onclick="toggleAppLock()"></button></div></div>
      <div class="rows tight mt8">
        ${krow("Device screen lock", ds === true ? `<span class="ok">set</span> — unlock uses your PIN, pattern, password or biometric` : ds === false ? `<span class="warn">not set</span> — set a screen lock in Android Settings to enable device authentication <button class="btn btn-ghost btn-sm" onclick="openSecuritySettings()">Open security settings</button>` : `<span class="mut">checked inside the app</span>`)}
        ${krow("Remembered session", "You stay signed in on this device; browser sessions survive dashboard restarts (idle 12 h, absolute 24 h)")}
        ${krow("Screen off / leaving the app", "UI rendering and background polling pause; services continue")}
        ${krow("Wallet lock", "Separate from dashboard access — locking the device never unlocks or locks the wallet by itself")}
      </div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic amber">${icon("shield")}</div><h2>Security Facts</h2></div>
      <div class="rows tight">
        ${krow("Listen address", "loopback only: 127.0.0.1:8080 (in-app dashboard or <code>adb forward</code>)")}
        ${krow("Browser sign-in", "device token → server-side 256-bit session (only its SHA-256 hash is stored on disk)")}
        ${krow("CSRF protection", "per-process token in <code>X-Z0-CSRF</code> header + SameSite=Strict cookie + loopback Origin check")}
        ${krow("RPC access", "node proxy: read-only whitelist; wallet: official z0-wallet binaries through the bridge")}
        ${krow("Secrets", "wallet passphrase only in memory while unlocked; tokens redacted from logs; no TLS off-loopback")}
        ${krow("Build", `${esc(String(s.app_version || "—"))} · embedded core ${esc(String(s.core_version || "—"))} · dashboard v7 · upstream z0 ${esc(String(s.upstream_z0_version || "—"))}`)}
      </div>
      ${nativeHas("openNodeScreen") || nativeHas("setSensitiveScreen")
        ? `<div class="note mt12" data-inapp-session><b>You stay signed in on this device.</b> The app keeps the dashboard session and restores it when you reopen the app — signing out and the classic dashboard link are for desktop browsers only. Use the native Node screen for service controls.</div>`
        : `<div class="rowf mt12"><a class="btn btn-ghost" href="/classic">Open classic dashboard (v5)</a><a class="btn btn-ghost" href="/logout">${icon("lock")}Log out</a></div>`}
    </div>
    <div class="card"><div class="card-h"><div class="card-ic red">${icon("power")}</div><h2>Stop All Services</h2></div>
      <div class="note">Stops the Z0 node, finality voter, wallet / staking daemon, dashboard and miner on this device. Nothing is deleted: the blockchain database, wallet files, voter key and voting journal, bonds and settings stay in place. Stopping also cancels a pending miner enable request, so the miner will not restart by itself. Open the Gabara Z0 Node app again (bring it back to the screen) to restart the node service.</div>
      <div class="rowf mt12"><button class="btn btn-danger" id="stopAllBtn" onclick="stopAllServices()">${icon("square")}Stop all services</button></div>
    </div>
  </div>`;
}
async function stopAllServices() {
  const ok = await confirmDlg({ title: "Stop all services", icon: "power", danger: true, confirmText: "Stop all services", body: "Stop the node, voter, wallet / staking, dashboard and miner now? A pending miner enable request is cancelled too, so the miner will not restart by itself.<br><br>Nothing is deleted. Automatic attestations and voting stop while the services are down; open the Gabara Z0 Node app again (bring it back to the screen) to restart the node service." });
  if (!ok) return;
  try {
    if (nativeHas("stopAllServices")) Z0Native.stopAllServices();
    else await postJ("/api/control", { action: "stop-all" });
    toast("Stopping all services…", "ok", 2600);
  } catch (e) {
    toast(e.message, "bad");
  }
}
function settingsBackup() {
  const ws = walletState();
  const wl = ws.wl;
  const p = S.perm && typeof S.perm === "object" ? S.perm : null;
  const fresh = p ? p.fresh_for_restore === true : null;
  const inApp = nativeHas("exportAppBackup");
  return `<div class="card"><div class="card-h"><div class="card-ic">${icon("key")}</div><h2>Backup &amp; Recovery</h2></div>
    <div class="rows tight">${krow("Last backup exported on this device", wl.last_backup_at ? fmtDay(wl.last_backup_at) : "never on this device")}${krow("Wallet file", "data/wallet/z0-wallet.json (official format, Argon2id + AES-256-GCM)")}${krow("Recovery phrase", ws.watchOnly ? "not applicable (watch-only)" : "24 words — shown once by Show recovery phrase")}</div>
    <div class="rowf mt12"><button class="btn btn-primary" onclick="doBackup()" ${!ws.unlocked || ws.watchOnly || ws.busy ? "disabled" : ""}>${icon("download")}Export backup + recovery key</button><button class="btn btn-ghost" onclick="doShowPhrase()" ${!ws.unlocked || ws.watchOnly || ws.busy ? "disabled" : ""}>${icon("key")}Show recovery phrase</button><button class="btn btn-ghost" onclick="doExportViewKey(false)" ${!ws.unlocked || ws.busy ? "disabled" : ""}>${icon("eye")}Export view key</button><button class="btn btn-ghost" onclick="doExportViewKey(true)" ${!ws.unlocked || ws.busy ? "disabled" : ""}>${icon("eye")}Export full view key</button></div>
    <div class="note mt8">${!ws.unlocked ? "Unlock the wallet to export backups or keys." : ws.watchOnly ? "Watch-only wallets can export view keys only." : "Sensitive exports ask for fresh confirmation and are shown once."}</div>
    <div class="rowf mt12"><button class="btn btn-soft" onclick="openRecoverModal()">${icon("shield")}Recovery options &amp; guidance</button></div>
  </div>
  <div class="card mt16"><div class="card-h"><div class="card-ic blue">${icon("upload")}</div><h2>Full App Backup (device migration)</h2><span class="sp"></span><span class="chip neutral">In the Android app</span></div>
    <div class="rows tight">${krow("What is included", "Wallet file + staking keystore, voter key and vote journal, wallet mode / auto-lock / miner settings, address book, update source, Storage Saver state and performance settings")}${krow("Not included", "Dashboard/RPC tokens and the P2P identity; the LAN voter address (run/voter.addr); device-lock settings (run/app-lock.json — the default ON applies after a restore); the per-install host id (run/machine-id); the blockchain database (<code>data/blocks.z0</code>, tens of GB, re-synced from peers; 60 GB or more of free internal storage recommended); logs; the passphrase sealed by the Android Keystore (it cannot leave the device)")}${krow("Encryption", "PBKDF2-HMAC-SHA256 + AES-256-GCM with your backup passphrase (at least 12 characters) — the passphrase is never stored")}${krow("Restore", "Available only on a fresh installation (no existing wallet, used voter identity or pending restore). Restored journals and staking keystore are kept aside under <code>run/previous-device/</code> and signing stays locked until you confirm the previous device is retired.")}${krow("Restore availability", fresh === true ? `<span class="ok">fresh installation — restore available</span>` : fresh === false ? `<span class="mut">only on a fresh installation (existing wallet, used voter identity or pending restore found)</span>` : `<span class="mut">available on a fresh installation only (checked inside the app)</span>`)}</div>
    ${ws.restorePending ? `<div class="banner warn mt12" id="bkRestorePending">${icon("shield")}<div class="bn-body"><b>Restored from backup — signing locked until you confirm the previous device is retired.</b><div class="note mt6">Preserved previous-device archive: <span class="mono tiny">${esc(String((p && p.restore_previous_dir) || "run/previous-device/"))}</span>. Voting and staking stay locked on this installation until you confirm; the preserved journals are never deleted, and fresh journals are created on the next start.</div></div></div><div class="rowf mt8"><button class="btn btn-primary" id="bkActivate" onclick="openActivateRestoreModal()">${icon("shield")}Confirm the previous device is retired…</button></div>` : ""}
    <div class="rowf mt12"><button class="btn btn-primary" id="bkExport" onclick="openExportBackupModal()" ${inApp && !ws.restorePending ? "" : "disabled title=\"" + (ws.restorePending ? "Activate the restored signing (or reset) before exporting a backup" : "Available inside the Gabara Z0 Node app") + "\""}>${icon("download")}Export app backup</button><button class="btn btn-ghost" id="bkImport" onclick="openImportBackupModal()" ${inApp && fresh !== false && !ws.restorePending ? "" : "disabled"}>${icon("upload")}Restore app backup</button></div>
    ${ws.restorePending ? `<div class="note mt8" id="bkExportPendingNote">Activate the restored signing (or reset) before exporting a backup — the restored vote journals are still quarantined.</div>` : ""}
    <div class="note mt8">Used for moving to a new device or from the test-signed build to the release-signed build. Same-signing app updates keep all app data automatically.</div>
  </div>`;
}
function settingsAdvanced() {
  const s = S.status || {};
  const ws = walletState();
  const onb = s.onboarding || {};
  return `<div class="grid g2">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("sliders")}</div><h2>Setup Wizard &amp; Onboarding</h2></div>
      <div class="rows tight">${krow("Setup completed", onb.done ? `<span class="ok">yes</span> · ${esc(String(onb.profile || "—"))} · ${esc(fmtTime(onb.at))}` : `<span class="warn">not completed</span>`)}</div>
      <div class="rowf mt12"><button class="btn btn-primary" onclick="startWizard(true)">${icon("sliders")}Run setup wizard</button><button class="btn btn-ghost" onclick="resetOnboarding()">${icon("rotate-ccw")}Reset onboarding</button></div>
      <div class="note mt8">The first-time setup walks through device compatibility, permissions and background settings, wallet creation / import / skip, dashboard security and the services to start. Re-running it never changes the blockchain data, wallet files, voter identity or bonds.</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic amber">${icon("shield")}</div><h2>Signing &amp; Release</h2></div>
      <div class="rows tight">${krow("Release", `${esc(String(s.app_version || "—"))} — official release (experimental, not security-audited)`)}${krow("Official release build", `the official release APK (app ${esc(String(s.app_version || "—"))}) is non-debuggable and signed with the production release keystore (<code>scripts/build_apk.sh</code> <code>Z0_RELEASE=1</code>); every official release uses the same key, and future releases install in place via the in-app updater without touching app data (wallet, voter key/journal, chain data, settings, Storage Saver state, token)`)}${krow("Test-signed / sideload builds", "debuggable development builds use a different signing identity and cannot install over an official release (or vice versa); moving between them needs the encrypted backup (Settings → Backup &amp; recovery)")}${krow("Provers", `${ws.wl.prover_pa2 ? "pa2 ✓" : "pa2 ✗"} · ${ws.wl.prover_sa2 ? "sa2 ✓" : "sa2 ✗"}`)}</div>
      <div class="note mt8">The dashboard never sends data off the device. It loads no external fonts, scripts or images.</div>
    </div>
  </div>`;
}

/* ---- About the Developer (Settings → About) ---- */
// Confirmed by Gabara (2026-12-29): the verified short Z0 receiving address. The Copy button,
// the click-to-copy address and the optional QR always use this complete string; the visual
// wrapping never truncates what gets copied.
const DONATION_ADDR = "z01zrpa7cchh9pwrjaj8nwt0hvjuyfk68fty9jxwgms80fp8qmxxgcf5ld2cfc";
function copyDonationAddress() {
  copyText(DONATION_ADDR, "Address copied!");
}
function openDonationQr() {
  openOverlay(
    `${modalHead("Donation QR code", "qr", "Optional — scan with a Z0 wallet to donate. Thank you for your support!")}
     <div style="text-align:center">
       <div id="donQr"><div class="loading"><span class="spinner"></span>Generating QR…</div></div>
       <div class="note" style="margin-top:12px">Short Z0 receiving address</div>
       <div class="don-addr mt8" style="text-align:left"><span class="a">${esc(DONATION_ADDR)}</span></div>
       <div class="rowf mt12" style="justify-content:center"><button class="btn btn-primary" onclick="copyDonationAddress()">${icon("copy")}Copy address</button></div>
       <div class="note mt8">Donations are completely optional.</div>
     </div>`
  );
  showQrEl(DONATION_ADDR, false, "donQr");
}
function settingsAbout() {
  const s = S.status || {};
  const ver = s.app_version || "";
  return `<div class="card about-dev">
    <div class="card-h"><div class="card-ic">${icon("user")}</div><h2>About the Developer</h2></div>
    <div class="about-brand">
      <div class="about-logo-plate"><img src="/brand/logo.jpg" alt="Gabara logo" class="about-logo" width="720" height="405"></div>
      <div class="about-brand-txt">
        <div class="about-name">GABARA</div>
        <div class="about-role">Independent Developer &amp; Z0 Enthusiast</div>
        <span class="chip ok">${icon("check-circle", "sm")}Made by Gabara</span>
      </div>
    </div>
    <div class="about-bio mt16">
      <p>I'm an independent investor and enthusiast who enjoys the Z0 project and believes in its potential.</p>
      <p>I'm not affiliated with the official Z0 development team. I created this application out of personal interest and a desire to make Z0 more accessible to everyone.</p>
      <p>My goal is to make running a node, staking, voting and managing Z0 easier on Android devices.</p>
    </div>
  </div>
  <div class="card mt16 about-support">
    <div class="card-h"><div class="card-ic">${icon("gift")}</div><h2>Support my work</h2></div>
    <div class="about-bio"><p>If you enjoy using the app and would like to support my work, any Z0 donation is greatly appreciated. Thank you for your support! :)</p></div>
    <div class="don-box">
      <div class="don-label">Z0 receiving address (short)</div>
      <div class="don-addr" id="donAddr" role="button" tabindex="0" title="Click to copy the complete address" onclick="copyDonationAddress()" onkeydown="if(event.key==='Enter'||event.key===' '){event.preventDefault();copyDonationAddress()}"><span class="a">${esc(DONATION_ADDR)}</span></div>
      <div class="rowf mt12">
        <button class="btn btn-primary" id="copyDonAddr" onclick="copyDonationAddress()">${icon("copy")}Copy address</button>
        <button class="btn btn-ghost" id="donQrBtn" onclick="openDonationQr()">${icon("qr")}Show QR code</button>
      </div>
      <div class="note mt8">${icon("info", "sm")} Donations are completely optional — every feature of the app stays available whether you donate or not. Tap the address or Copy to copy the complete address.</div>
    </div>
  </div>
  <div class="card mt16"><div class="card-h"><div class="card-ic blue">${icon("info")}</div><h2>About this app</h2></div>
    <div class="rows tight">${krow("App", "Gabara z0 Node " + esc(ver || "—"))}${krow("Embedded core (z0d)", esc(String(s.core_version || "—")) + (s.upstream_z0_version ? " · upstream z0 " + esc(String(s.upstream_z0_version)) : ""))}${krow("Privacy", "Local only — no accounts, no analytics, no external requests")}${krow("Coin / network", "Z0 (z0-main) — independent community app, not affiliated with the official team")}</div>
  </div>`;
}

/* ---- Performance profiles (Settings → Performance; run/perf.json) ---- */
const PERF_CHOICES = [
  ["auto", "Automatic", "Adapts to the device: 5 s dashboard refresh, animations on, optional miner uses the configured threads."],
  ["low", "Low resource", "Smallest footprint: dashboard refresh every 15 s, animations off, optional miner capped to 1 CPU thread."],
  ["balanced", "Balanced", "Dashboard refresh every 8 s, animations on, optional miner capped to 2 CPU threads."],
  ["high", "High performance", "Dashboard refresh every 5 s, animations on, no extra caps."],
  ["server", "Dedicated 24/7 server", "Steady, quiet operation: refresh every 10 s, animations off; charts still record every minute."],
  ["custom", "Custom", "Choose the dashboard refresh interval, animations and the optional miner's thread cap yourself."],
];
const PERF_NAMES = { auto: "Automatic", low: "Low resource", balanced: "Balanced", high: "High performance", server: "Dedicated 24/7 server", custom: "Custom" };
function perfPollSecs() {
  const p = S.perf || {};
  const prof = p.profile || "auto";
  if (prof === "custom") return Math.min(60, Math.max(3, Math.round(num(p.poll_secs, 5))));
  return ({ auto: 5, low: 15, balanced: 8, high: 5, server: 10 })[prof] || 5;
}
function perfReduceAnim() {
  const p = S.perf || {};
  const prof = p.profile || "auto";
  if (prof === "custom") return !!p.reduce_anim;
  return ({ auto: false, low: true, balanced: false, high: false, server: true })[prof] || false;
}
function applyPerf() {
  document.body.classList.toggle("reduce-anim", perfReduceAnim());
  restartPolling();
}
function perfDraft() {
  if (!S.perfDraft) {
    const c = S.perf || {};
    S.perfDraft = { profile: c.profile || "auto", poll_secs: c.poll_secs != null ? c.poll_secs : 5, reduce_anim: !!c.reduce_anim, miner_max_workers: c.miner_max_workers != null ? c.miner_max_workers : null };
  }
  return S.perfDraft;
}
function setPerfChoice(p) {
  const d = perfDraft();
  d.profile = p;
  renderView(true);
}
async function savePerf() {
  const d = perfDraft();
  const body = {
    profile: d.profile,
    poll_secs: d.profile === "custom" ? Math.round(num(d.poll_secs, 5)) : null,
    reduce_anim: d.profile === "custom" ? !!d.reduce_anim : false,
    miner_max_workers: d.profile === "custom" && d.miner_max_workers !== null && d.miner_max_workers !== "" ? Math.round(num(d.miner_max_workers, 1)) : null,
  };
  try {
    const r = await postJ("/api/perf", body);
    S.perf = { profile: r.profile || "auto", poll_secs: r.poll_secs != null ? r.poll_secs : null, reduce_anim: !!r.reduce_anim, miner_max_workers: r.miner_max_workers != null ? r.miner_max_workers : null };
    S.perfDraft = null;
    applyPerf();
    toast("Performance profile saved: " + (PERF_NAMES[S.perf.profile] || S.perf.profile), "ok");
    renderView(true);
  } catch (e) {
    toast(e.message, "bad");
  }
}
function settingsPerformance() {
  const d = perfDraft();
  const cur = S.perf || {};
  const eff = perfPollSecs();
  const reduce = perfReduceAnim();
  const cap = d.profile === "low" ? 1 : d.profile === "balanced" ? 2 : (d.profile === "custom" && d.miner_max_workers !== null && d.miner_max_workers !== "" ? Math.round(num(d.miner_max_workers, 64)) : null);
  const opt = PERF_CHOICES.map(([id, name, desc]) => `<button type="button" class="opt ${d.profile === id ? "on" : ""}" role="radio" aria-checked="${!!(d.profile === id)}" onclick="setPerfChoice('${id}')"><b>${esc(name)}</b><span>${esc(desc)}</span></button>`).join("");
  let custom = "";
  if (d.profile === "custom") {
    custom = `<div class="rows tight mt12">
      ${krow("Dashboard refresh interval (seconds, 3–60)", `<input id="pf.poll" class="input" style="max-width:110px" inputmode="numeric" oninput="perfDraft().poll_secs=this.value" value="${esc(String(d.poll_secs != null ? d.poll_secs : 5))}">`)}
      ${krow("Reduce animations", `<label style="display:inline-flex;align-items:center;gap:8px;cursor:pointer"><input type="checkbox" ${d.reduce_anim ? "checked" : ""} onchange="perfDraft().reduce_anim=this.checked"> turn off transitions and chart drawing animation</label>`)}
      ${krow("Miner thread cap (optional, 1–64)", `<input id="pf.mw" class="input" style="max-width:110px" inputmode="numeric" placeholder="no cap" oninput="perfDraft().miner_max_workers=this.value" value="${esc(d.miner_max_workers != null ? String(d.miner_max_workers) : "")}">`)}
    </div>`;
  }
  return `<div class="card">
    <div class="card-h"><div class="card-ic">${icon("activity")}</div><h2>Performance Profile</h2><span class="sp"></span><span class="chip ${cur.profile ? "ok" : "neutral"}">Active: ${esc(PERF_NAMES[cur.profile || "auto"] || cur.profile || "Automatic")}</span></div>
    <div class="note">Profiles adjust <b>non-essential</b> work only: how often this dashboard refreshes, animations, chart redraws and — for the optional pool miner — a thread cap. <b>Blockchain verification, synchronization, staking (attestation) and voting are never reduced</b> by any profile. Saved on this device in <code>run/perf.json</code>.</div>
    ${opt}
    ${custom}
    <div class="rowf mt12"><button class="btn btn-primary" id="perfSave" onclick="savePerf()">${icon("check")}Save profile</button><span class="note">Active now: refresh every ${eff} s · animations ${reduce ? "off" : "on"}${cap != null ? " · miner cap " + cap + " thread(s)" : ""}</span></div>
  </div>
  <div class="card mt16"><div class="card-h"><div class="card-ic blue">${icon("info")}</div><h2>What each profile changes</h2></div>
    <div class="table-wrap"><table class="tbl"><thead><tr><th>Profile</th><th>Dashboard refresh</th><th>Animations</th><th>Miner thread cap</th></tr></thead><tbody>
      <tr><td><b>Automatic</b></td><td>5 s</td><td>on</td><td>configured threads</td></tr>
      <tr><td><b>Low resource</b></td><td>15 s</td><td>off</td><td>1</td></tr>
      <tr><td><b>Balanced</b></td><td>8 s</td><td>on</td><td>2</td></tr>
      <tr><td><b>High performance</b></td><td>5 s</td><td>on</td><td>configured threads</td></tr>
      <tr><td><b>Dedicated 24/7 server</b></td><td>10 s</td><td>off</td><td>configured threads</td></tr>
      <tr><td><b>Custom</b></td><td>3–60 s</td><td>on/off</td><td>optional 1–64</td></tr>
    </tbody></table></div>
    <div class="note mt8">Telemetry is still recorded once a minute (the charts and stability record are never thinned out by a profile), and the node, voter, wallet and staking processes keep their fixed settings.</div>
  </div>`;
}

/* ---- System → Device (Phase 21) ---- */
const BG_GUIDES = {
  samsung: { name: "Samsung (One UI)", match: /samsung/i, steps: [
    "Settings → Battery → Background usage limits → make sure Gabara Z0 Node is NOT in \"Sleeping apps\"; add it to \"Never sleeping apps\".",
    "Settings → Apps → Gabara Z0 Node → Battery → choose \"Unrestricted\".",
    "Turn off \"Put unused apps to sleep\" if the node still stops overnight.",
    "In the app, tap \"Allow running in background\" so the battery-optimisation exemption shows ON.",
  ] },
  google: { name: "Google Pixel (Android)", match: /google/i, steps: [
    "Settings → Apps → Gabara Z0 Node → App battery usage → Unrestricted.",
    "Keep Adaptive Battery on unless the node is paused while idle.",
    "In the app, tap \"Allow running in background\".",
  ] },
  xiaomi: { name: "Xiaomi / Redmi / POCO (MIUI, HyperOS)", match: /xiaomi|redmi|poco/i, steps: [
    "Settings → Apps → Manage apps → Gabara Z0 Node → Autostart: ON.",
    "App battery saver → No restrictions.",
    "Lock the app in Recents (pull down on its card → padlock) to keep the service alive.",
    "In the app, tap \"Allow running in background\".",
  ] },
  bbk: { name: "OnePlus / Oppo / Realme (OxygenOS, ColorOS)", match: /oneplus|oppo|realme/i, steps: [
    "Settings → Battery → Battery optimisation → Gabara Z0 Node → Don't optimise.",
    "App info → Battery usage → Allow background activity.",
    "Lock the app in Recents.",
  ] },
  vivo: { name: "Vivo / iQOO (Funtouch, OriginOS)", match: /vivo|iqoo/i, steps: [
    "Settings → Battery → Background power consumption management → Gabara Z0 Node → Allow.",
    "iManager → App manager → Autostart: ON.",
    "Lock the app in Recents.",
  ] },
  honor: { name: "Honor (MagicOS)", match: /honor/i, steps: [
    "Settings → Battery → App launch → Gabara Z0 Node: Manage manually, with Auto-launch and Run in background ON.",
    "Settings → Apps → Gabara Z0 Node → Battery → Unrestricted.",
  ] },
  motorola: { name: "Motorola", match: /motorola|moto/i, steps: [
    "Settings → Apps → Gabara Z0 Node → Battery → Unrestricted.",
    "Turn off battery saver while the node runs 24/7.",
  ] },
  lenovo: { name: "Lenovo", match: /lenovo/i, steps: [
    "Settings → Apps → Gabara Z0 Node → Battery → Unrestricted.",
    "Turn off battery saver while the node runs 24/7.",
  ] },
  asus: { name: "ASUS", match: /asus/i, steps: [
    "Settings → Battery → Battery optimisation → Gabara Z0 Node → Unrestricted.",
    "Disable PowerMaster / battery saver while the node runs 24/7.",
  ] },
  generic: { name: "Other Android devices", match: /.*/, steps: [
    "Settings → Apps → Gabara Z0 Node → Battery → Unrestricted / allow background activity.",
    "Exclude the app from battery optimisation / sleeping apps.",
    "Keep the device on USB power.",
    "In the app, tap \"Allow running in background\".",
  ] },
};
function bgGuide(man) {
  const m = String(man || "");
  for (const k of Object.keys(BG_GUIDES)) { if (k !== "generic" && BG_GUIDES[k].match.test(m)) return BG_GUIDES[k]; }
  return BG_GUIDES.generic;
}
function systemDevice() {
  const s = S.status || {};
  const d = s.device && typeof s.device === "object" ? s.device : null;
  const y = s.system || {};
  const st = s.storage || {};
  const est = y.storage_est || {};
  const n = s.node || {};
  const hasDev = !!d;
  const abis = hasDev && Array.isArray(d.abis) ? d.abis : [];
  const abiOk = hasDev ? (d.abi_supported === true || abis.indexOf("arm64-v8a") >= 0) : null;
  const cores = hasDev ? num(d.cores) : null;
  const ramTot = hasDev && num(d.ram_total_mb) != null ? num(d.ram_total_mb) : (num(y.mem_total_kb) != null ? Math.round(num(y.mem_total_kb) / 1024) : null);
  const ramAvail = hasDev && num(d.ram_avail_mb) != null ? num(d.ram_avail_mb) : (num(y.mem_available_kb) != null ? Math.round(num(y.mem_available_kb) / 1024) : null);
  const freeKb = num(y.storage_avail_kb);
  const freeGb = freeKb != null ? freeKb * 1024 / 1e9 : null;
  const chainGb = num(st.chain_logical_bytes) != null ? num(st.chain_logical_bytes) / 1e9 : null;
  const sizing = storageStats(st, y);
  const daysLeft = sizing.daysLeft;
  const daysStop = null;
  const ua = navigator.userAgent || "";
  const chrome = (ua.match(/Chrome\/([0-9.]+)/) || [])[1] || "";
  const andv = (ua.match(/Android ([0-9.]+)/) || [])[1] || "";
  const win = window.innerWidth + " × " + window.innerHeight + " px";
  const orient = window.innerWidth >= window.innerHeight ? "landscape" : "portrait";
  const guide = bgGuide(hasDev ? d.manufacturer : "");
  const chip = (ok, txtOk, txtBad, txtUnknown) => ok === true ? `<span class="chip ok">${icon("check", "sm")}${esc(txtOk)}</span>` : ok === false ? `<span class="chip bad">${icon("x", "sm")}${esc(txtBad)}</span>` : `<span class="chip neutral">${esc(txtUnknown)}</span>`;
  const dev = hasDev
    ? [d.manufacturer, d.model].filter(Boolean).join(" ")
    : "";
  let html = `<div class="split">
    <div class="card"><div class="card-h"><div class="card-ic blue">${icon("cpu")}</div><h2>Device Detection</h2><span class="sp"></span>${abiOk === true ? `<span class="chip ok">${icon("check", "sm")}ARM64 supported</span>` : abiOk === false ? `<span class="chip bad">${icon("x", "sm")}Unsupported CPU</span>` : `<span class="chip neutral">tablet app data</span>`}</div>
      <div class="rows tight">
        ${krow("Manufacturer / model", hasDev ? esc(dev || "—") + (d.device && d.device !== d.model ? ` · <span class="mono tiny">${esc(String(d.device))}</span>` : "") : "— (in-app only)")}
        ${krow("Android", hasDev ? `${esc(String(d.release || "—"))} · API ${esc(String(d.sdk != null ? d.sdk : "—"))}` : (andv ? `Android ${esc(andv)}` : "—"))}
        ${krow("CPU architecture", abis.length ? `<span class="mono tiny">${esc(abis.join(", "))}</span>` : "—")}
        ${krow("CPU cores", cores != null ? String(cores) : "—")}
        ${krow("RAM total / available", ramTot != null ? `${fmtN(ramTot)} MB` + (ramAvail != null ? ` · ${fmtN(ramAvail)} MB free` : "") : "—")}
        ${krow("Storage free", freeGb != null ? fmtBytes(freeGb * 1e9) : "—")}
        ${krow("Filesystem / hole punch", st.fs_type ? `${esc(String(st.fs_type))} · ${st.punch_supported === true ? `<span class="ok">supported</span>` : st.punch_supported === false ? `<span class="warn">not supported</span>` : `<span class="warn">unknown (checking)</span>`}` : "—")}
        ${krow("Battery / thermal", y.battery_level != null ? `${esc(String(Math.round(num(y.battery_level))))}%${y.battery_temp_c != null ? " · " + esc(Number(y.battery_temp_c).toFixed(1)) + " °C" : ""}${y.thermal_status != null ? " · thermal " + esc(String(y.thermal_status)) : ""}` : "—")}
        ${krow("Window (live)", `${esc(win)} · DPR ${esc(String(window.devicePixelRatio || 1))} · ${orient}${"ontouchstart" in window ? " · touch" : ""}`)}
        ${krow("Android WebView", chrome ? `Chromium ${esc(chrome)}${andv ? " on Android " + esc(andv) : ""}` : esc(ua.slice(0, 80)))}
        ${krow("Network", (typeof navigator.onLine === "boolean" ? navigator.onLine : y.network_up !== false) ? `<span class="ok">online</span>` : `<span class="warn">offline</span>`)}
      </div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic">${icon("shield")}</div><h2>Feature Compatibility</h2></div>
      <div class="table-wrap"><table class="tbl"><thead><tr><th>Feature</th><th>This device</th><th>Notes</th></tr></thead><tbody>
        <tr><td><b>Full node (z0d)</b></td><td>${chip(abiOk === false ? false : (freeKb != null && freeKb < 10 * 1048576 ? null : true), "Supported", "Unsupported CPU", "Limited")}</td><td>${abiOk === false ? "Needs an ARM64 (arm64-v8a) device." : (freeGb != null && freeGb < 60 ? `Only ${fmtBytes(freeGb * 1e9)} free — below the 60 GB or more recommended for an unpruned mainnet node (requirements grow as the blockchain grows).` : "ARM64 binaries bundled. On a fresh installation Gabara Storage Saver is enabled by default and activates automatically after the first full sync with the one-day profile (2,880 blocks, about one day; older proofs beyond that may be pruned). You can switch to the seven-day profile (20,160 blocks) in Node &amp; Storage → Storage → Storage retention profiles.")}</td></tr>
        <tr><td><b>Finality voting</b></td><td>${chip(abiOk === false ? false : true, "Supported", "Unsupported CPU", "—")}</td><td>z0-voter is spawned by z0d; voter key &amp; journal stay on this device.</td></tr>
        <tr><td><b>Wallet (send / receive)</b></td><td>${chip(abiOk === false ? false : true, "Supported", "Unsupported CPU", "—")}</td><td>Official z0-wallet / z0-wallet-rpc bundles (restricted to loopback).</td></tr>
        <tr><td><b>Staking &amp; rewards</b></td><td>${chip(abiOk === false ? false : true, "Supported", "Unsupported CPU", "—")}</td><td>Unbond exit takes 8 epochs on mainnet.</td></tr>
        <tr><td><b>Optional pool mining</b></td><td>${chip(abiOk === false ? false : true, "Supported", "Unsupported CPU", "—")}</td><td>Off by default; pool only; thermal / battery / charging guards apply.${cores ? " " + cores + " CPU cores detected." : ""}</td></tr>
        <tr><td><b>External storage (microSD / USB)</b></td><td><span class="chip neutral">Not in this build</span></td><td>Chain data stays in app-private internal storage; exFAT has no hole punching.</td></tr>
        <tr><td><b>x86_64 emulators / 32-bit ARM</b></td><td><span class="chip neutral">Unsupported</span></td><td>The node, voter and wallet binaries are ARM64 (arm64-v8a) only and are rejected on other CPUs.</td></tr>
      </tbody></table></div>
      <div class="note mt8">Verdicts are computed from the detected hardware and current free space. Only ARM64 devices with enough free storage can run the full node; wallet-only use on other devices is not offered by this build.</div>
    </div>
  </div>`;
  html += `<div class="split mt16">
    <div class="card"><div class="card-h"><div class="card-ic">${icon("drive")}</div><h2>Storage Sizing</h2></div>
      <div class="rows tight">${krow("Chain data now", chainGb != null ? fmtBytes(chainGb * 1e9) + " logical" + (st.chain_allocated_bytes != null ? " · " + fmtBytes(st.chain_allocated_bytes) + " allocated" : "") : "—")}${krow("Measured daily growth", sizing.growthB != null ? (sizing.growthB < 1048576 ? "Below 1 MB/day (measured physical)" : fmtBytes(sizing.growthB) + "/day (measured physical)") : sizing.syncPhase === "syncing" ? "Calculating after synchronisation" : "— (collecting samples)")}${krow("Available storage", freeGb != null ? fmtBytes(freeGb * 1e9) : "—")}${krow("Time to the stop reserve", (() => { const fv = saverForecastView(st, S.status || {}); if (!fv) return "Forecast unavailable"; return `${esc(fv.timeText)} — ${esc(fv.timeSub)}` + (fv.fc.scenario && fv.fc.scenario.applicable === true && numOrNull(fv.fc.scenario.days) != null ? " · constant-rate scenario ~" + esc(fcDays2(fv.fc.scenario.days)) + " days (not a forecast or an expiry date)" : ""); })())}</div>
      <div class="note mt8">Requirement for an unpruned full node: 60 GB or more free — requirements grow as the blockchain grows. Time to the stop reserve comes from the retention forecast (measured post-fill growth only; the constant-rate scenario is labelled and is not a forecast). Model projections are never shown as measurements. The storage guard warns at 30 / 20 / 10 / 5 GB and stops z0d gracefully below the configured stop reserve (it resumes above 8 GB); your keys and chain data are never deleted.</div>
    </div>
    <div class="card"><div class="card-h"><div class="card-ic amber">${icon("battery")}</div><h2>Background Reliability — ${esc(guide.name)}</h2></div>
      <div class="note">The app already uses an Android foreground service, START_STICKY restart, a 15-minute watchdog alarm and boot restart. Some manufacturers still freeze or kill background apps; use these settings for this device:</div>
      <ol style="margin:8px 0 0 18px;padding:0;line-height:1.6;font-size:12.5px;color:var(--fg-2)">${guide.steps.map((x) => `<li>${esc(x)}</li>`).join("")}</ol>
      <div class="note mt8">These instructions are guidance only — the app never changes system settings for you and never bypasses Android security.</div>
    </div>
  </div>`;
  return html;
}

async function setThemeChoice(t) {
  if (!GabaraLooks.valid(t)) return;
  S.prefs.theme = t;
  savePrefs();
  applyTheme();
  renderTopbar();
  renderView(true);
  const b = document.querySelector('[data-gz-choice="' + t + '"]');
  if (b) b.focus({ preventScroll: true });
}
function toggleAlert(k) {
  if (!S.prefs.alerts) S.prefs.alerts = {};
  S.prefs.alerts[k] = !S.prefs.alerts[k];
  savePrefs();
  renderView(true);
}
async function setMode(m) {
  const cur = walletState().mode;
  if (m === cur) return;
  const ok = await confirmDlg({ title: "Change wallet mode", icon: "wallet", danger: m !== "full", confirmText: "Switch mode", body: `Switch wallet mode from <b>${esc(cur)}</b> to <b>${esc(m)}</b>? The wallet session and staking daemon are stopped first; the encrypted wallet file stays in place.` });
  if (!ok) return;
  try {
    await postJ("/api/wallet/mode", { mode: m });
    S.extra = {};
    S.walletAt = 0;
    S.bonds = null;
    ["vk.pass", "vk.pass2", "wu.pass"].forEach((k) => delete S.forms[k]);
    toast("Wallet mode: " + m, "ok");
    await refreshStatus(true);
    openTab("wallet");
  } catch (e) {
    toast(e.message, "bad");
  }
}
async function saveLockMinutes() {
  const v = parseInt(S.forms["st.lockmin"] !== undefined ? S.forms["st.lockmin"] : formOr("st.lockmin", "15"), 10);
  try {
    const r = await postJ("/api/settings/lock_minutes", { minutes: isNaN(v) ? 15 : v });
    delete S.forms["st.lockmin"];
    toast("Auto-lock: " + (r.minutes ? r.minutes + " min" : "never"), "ok");
    await refreshStatus(true);
    renderView(true);
  } catch (e) {
    toast(e.message, "bad");
  }
}
async function resetOnboarding() {
  const ok = await confirmDlg({ title: "Reset onboarding", icon: "rotate-ccw", body: "Reset the first-time setup state so the wizard runs again on the next visit? Nothing else changes (wallet, voter, node and bonds are untouched).", confirmText: "Reset", danger: true });
  if (!ok) return;
  try {
    await postJ("/api/onboarding/reset", {});
    // Forget the remembered completion and any half-finished wizard progress.
    setCookie(WIZ_COOKIE, "");
    S.wizard.completed = false;
    S.wizard.dismissed = false;
    toast("Onboarding reset", "ok");
    await refreshStatus(true);
    renderView(true);
  } catch (e) {
    toast(e.message, "bad");
  }
}

/* ------------------------------------------------------------------------------------------------
   20. First-time setup wizard — 5 steps:
       1. Welcome & device compatibility      4. Dashboard security
       2. Permissions & background settings   5. Services to start
       3. Wallet: create, import or skip
   Shown automatically on a fresh installation (onboarding.json not done) and re-runnable from
   Settings → Advanced → Run setup wizard. It never starts staking, never touches existing chain
   data, wallet files or the voter identity.
   ------------------------------------------------------------------------------------------------ */
const WIZ_STEPS = ["Welcome", "Permissions & background", "Wallet", "Dashboard security", "Services"];
function profileHasWallet(p) {
  return p === "node-wallet-staking" || p === "complete";
}
// rc11: non-secret wizard progress (step and choices — never passphrases or recovery phrases) is
// remembered in a small first-party cookie so a WebView reload or poll cannot restart the setup
// at step 1. `done` records a completed/skipped setup so the wizard is not reopened automatically.
const WIZ_COOKIE = "z0wiz";
function wizardProgressLoad() {
  try {
    const raw = getCookie(WIZ_COOKIE);
    if (!raw) return null;
    const j = JSON.parse(raw);
    return j && typeof j === "object" ? j : null;
  } catch (e) {
    return null;
  }
}
function wizardProgressSave() {
  try {
    setCookie(
      WIZ_COOKIE,
      JSON.stringify({
        step: clamp(num(S.wizard.step, 0), 0, 4),
        profile: S.wizard.profile || "node-voter",
        wallet: S.wizard.wallet || "skip",
        svc: { node: !(S.wizard.svc && S.wizard.svc.node === false), miner: !!(S.wizard.svc && S.wizard.svc.miner) },
        done: S.wizard.completed === true ? 1 : 0,
      })
    );
  } catch (e) {}
}
function wizardLocallyDone() {
  const p = wizardProgressLoad();
  return !!(p && p.done === 1);
}
function startWizard(force) {
  // Never open a second setup window: an open wizard ignores a second automatic start.
  if (S.wizard.open && !force) return;
  const s = S.status || {};
  const savedRaw = force ? null : wizardProgressLoad();
  // A completed setup is never resumed; only an unfinished wizard restores its step and choices.
  const saved = savedRaw && savedRaw.done !== 1 ? savedRaw : null;
  S.wizard.step = saved && saved.step != null ? clamp(num(saved.step, 0), 0, 4) : 0;
  S.wizard.profile = saved && saved.profile ? String(saved.profile) : force ? (s.onboarding && s.onboarding.profile) || "node-voter" : "node-voter";
  S.wizard.mode = walletState().mode === "external" ? "external" : "full";
  S.wizard.wallet = saved && saved.wallet ? String(saved.wallet) : "skip";
  S.wizard.walletCreated = false;
  S.wizard.svc = saved && saved.svc && typeof saved.svc === "object" ? { node: saved.svc.node !== false, miner: saved.svc.miner === true } : { node: true, miner: false };
  S.wizard.completed = false;
  S.wizard.open = true;
  S.wizard.dismissed = false;
  const p = fetchPermStatus();
  if (p) S.perm = p;
  ensureAccessData();
  renderWizard();
  wizardProgressSave();
}
function closeWizard() {
  S.wizard.open = false;
  S.wizard.dismissed = true;
  overlayKind = null;
  overlaySensitive = false;
  setSensitiveScreen(false);
  const o = $("overlay");
  if (o) {
    o.innerHTML = "";
    document.documentElement.style.overflow = "";
  }
  overlayOnClose = null;
}
function wizWalletChoice(c) {
  S.wizard.wallet = c;
  wizardProgressSave();
  renderWizard();
}
function wizToggleSvc(k) {
  S.wizard.svc = S.wizard.svc || { node: true, miner: false };
  S.wizard.svc[k] = !S.wizard.svc[k];
  wizardProgressSave();
  renderWizard();
}
function wizProfile() {
  const ws = walletState();
  const svc = S.wizard.svc || {};
  if (S.wizard.walletCreated || ws.exists) return svc.miner ? "complete" : "node-wallet-staking";
  return svc.miner ? "node-mining" : "node-voter";
}
async function wizEnsureFullMode() {
  const ws = walletState();
  if (ws.mode === "full") return;
  if (ws.exists) throw new Error("A wallet file already exists in " + ws.mode + " mode — switch it on the Wallet page first.");
  await postJ("/api/wallet/mode", { mode: "full" });
  await refreshStatus(true);
}
async function wizCreateWallet() {
  const p = String(formOr("wz.pass", ""));
  const p2 = String(formOr("wz.pass2", ""));
  if (p.length < 8) {
    toast("Passphrase must be at least 8 characters", "bad");
    return;
  }
  if (p !== p2) {
    toast("Passphrases do not match", "bad");
    return;
  }
  const ok = await confirmDlg({ title: "Create wallet", icon: "wallet", body: "A new wallet file will be created on this device and a fresh <b>24-word recovery phrase</b> shown once. If you lose both the passphrase and the recovery phrase the funds are gone. Continue?", confirmText: "Create wallet" });
  if (!ok) return;
  try {
    await wizEnsureFullMode();
  } catch (e) {
    toast(e.message, "bad");
    return;
  }
  const j = await runJob({ cmd: "create", args: { passphrase: p } }, { title: "Create wallet", icon: "wallet", hint: "Generating keys and encrypting the wallet file…", action: "create the wallet", onDone: () => { delete S.forms["wz.pass"]; delete S.forms["wz.pass2"]; clearSealedIfAny(); } });
  if (S.wizard.open) overlayOnClose = () => { setTimeout(() => { if (S.wizard.open) renderWizard(); }, 0); };
  if (j && j.exit === 0) {
    S.wizard.walletCreated = true;
    toast("Wallet created — write down the recovery phrase shown above now", "ok", 3600);
    await refreshStatus(true);
  }
}
async function wizImportWallet() {
  const phrase = String(formOr("wz.phrase", "")).trim();
  const pass = String(formOr("wz.ippass", ""));
  const birthday = String(formOr("wz.birthday", "0")).trim() || "0";
  if (phrase.split(/\s+/).length !== 24) {
    toast("The recovery phrase must be 24 words", "bad");
    return;
  }
  if (pass.length < 8) {
    toast("Passphrase must be at least 8 characters", "bad");
    return;
  }
  const ok = await confirmDlg({ title: "Import wallet", icon: "rotate-ccw", body: "The wallet will be restored from the 24-word phrase and start scanning the chain from the birthday height. Continue?", confirmText: "Import wallet" });
  if (!ok) return;
  try {
    await wizEnsureFullMode();
  } catch (e) {
    toast(e.message, "bad");
    return;
  }
  const j = await runJob({ cmd: "restore", args: { phrase, passphrase: pass, birthday } }, { title: "Import wallet", icon: "rotate-ccw", hint: "Deriving keys and scanning the chain…", action: "import the wallet", onDone: () => { delete S.forms["wz.phrase"]; delete S.forms["wz.ippass"]; delete S.forms["wz.birthday"]; clearSealedIfAny(); } });
  if (S.wizard.open) overlayOnClose = () => { setTimeout(() => { if (S.wizard.open) renderWizard(); }, 0); };
  if (j && j.exit === 0) {
    S.wizard.walletCreated = true;
    toast("Wallet imported — unlock it on the Wallet tab after setup", "ok", 3600);
    await refreshStatus(true);
  }
}
function renderWizard() {
  if (!S.wizard.open) return;
  // Never replace an open confirm/job dialog with the wizard; it is restored when the dialog closes.
  if (overlayKind === "dialog") return;
  const o = $("overlay");
  if (!o) return;
  const existing = o.querySelector(".wiz-modal");
  const prevScroll = existing ? existing.scrollTop : 0;
  const s = S.status || {};
  const y = s.system || {};
  const n = s.node || {};
  const d = s.device && typeof s.device === "object" ? s.device : null;
  const p = S.perm && typeof S.perm === "object" ? S.perm : null;
  const step = clamp(num(S.wizard.step, 0), 0, 4);
  const total = WIZ_STEPS.length;
  const bar = (cur) => `<div class="wiz-bar">${Array.from({ length: total }, (_, i) => `<i style="background:${i <= cur ? "var(--grad-primary)" : "var(--surface-3)"}"></i>`).join("")}</div>`;
  const head = (ic, title, sub) => `<div class="wiz-step-h">${icon(ic, "lg")}<div><div class="don-label">Step ${step + 1} of ${total} · ${esc(WIZ_STEPS[step])}</div><h2>${esc(title)}</h2>${sub ? `<div class="note">${sub}</div>` : ""}</div></div>`;
  const foot = (back, nextLabel, nextFn, nextDisabled, extra) => `<div class="modal-foot">${back ? `<button class="btn btn-ghost" onclick="wizBack()">${icon("chev-left")}Back</button>` : ""}<span class="sp"></span>${extra || ""}<button class="btn btn-primary" onclick="${nextFn}" ${nextDisabled ? "disabled" : ""}>${esc(nextLabel)} ${icon("chev-right")}</button></div>`;
  let body = "";

  if (step === 0) {
    const abis = d && Array.isArray(d.abis) ? d.abis : [];
    const abiOk = d ? d.abi_supported === true || abis.indexOf("arm64-v8a") >= 0 : null;
    const devName = d ? [d.manufacturer, d.model].filter(Boolean).join(" ") : "";
    const freeGb = num(y.storage_avail_kb) != null ? num(y.storage_avail_kb) * 1024 / 1e9 : null;
    const ramMb = d && num(d.ram_total_mb) != null ? num(d.ram_total_mb) : null;
    const fresh = p ? p.fresh_for_restore === true : null;
    body += `<div class="wiz-step-h"><div class="wiz-logo"><img src="/brand/logo.jpg" alt="Gabara z0 Node" width="720" height="405"></div><div><div class="don-label">Step 1 of 5 · Welcome</div><h2>Welcome to Gabara Z0 Node</h2><div class="note">Run a Z0 node, vote and optionally stake on this device. This short setup checks compatibility, explains the permissions for 24/7 operation, and lets you create or import a wallet, review dashboard security and choose the services to start.</div></div></div>${bar(0)}`;
    body += `<div class="card"><div class="card-h"><div class="card-ic blue">${icon("cpu")}</div><h2>Device Compatibility</h2><span class="sp"></span>${abiOk === true ? `<span class="chip ok">${icon("check", "sm")}Compatible</span>` : abiOk === false ? `<span class="chip bad">${icon("x", "sm")}Unsupported CPU</span>` : `<span class="chip neutral">Checking…</span>`}</div>
      <div class="rows tight">
        ${krow("Device", d ? esc(devName || "—") : "— (device details appear inside the app)")}
        ${krow("Android", d ? `${esc(String(d.release || "—"))} · API ${esc(String(d.sdk != null ? d.sdk : "—"))}` : "—")}
        ${krow("CPU architecture", abis.length ? `<span class="mono tiny">${esc(abis.join(", "))}</span>` : "—")}
        ${krow("RAM / CPU cores", ramMb != null ? `${fmtN(ramMb)} MB` + (d && d.cores ? ` · ${esc(String(d.cores))} cores` : "") : "—")}
        ${krow("Storage free", freeGb != null ? freeGb.toFixed(1) + " GB" : "—")}
      </div>
      ${abiOk === false ? `<div class="banner bad mt12">${icon("alert")}<div class="bn-body"><b>This device's CPU is not supported.</b> Gabara Z0 Node needs an ARM64 (arm64-v8a) device; the node, voter, wallet and miner binaries cannot run here, so the node will not be started.</div></div>` : abiOk === true ? `<div class="banner ok mt12">${icon("check-circle")}<div class="bn-body"><b>This device is compatible.</b> The Z0 node, finality voter, wallet and miner run natively on ARM64 — no Termux, ADB, Python, Rust, Docker, root or PC needed.</div></div>` : ""}
      ${freeGb != null && freeGb < 60 ? `<div class="banner warn mt8">${icon("drive")}<div class="bn-body">Free storage is ${freeGb.toFixed(1)} GB. An unpruned node keeps the whole chain on this device and keeps growing. 60 GB or more of free internal storage is recommended for an unpruned node — requirements grow as the blockchain grows. On a fresh installation Gabara Storage Saver is enabled by default: after the first full synchronisation it arms the one-day profile (2,880 blocks, about one day; older proofs beyond that may be pruned; no network finality needed). You can switch to the seven-day profile (20,160 blocks) in Node &amp; Storage → Storage → Storage retention profiles. The app warns below 30 / 20 / 10 / 5 GB and stops the node gracefully below 5 GB (resuming above 8 GB).</div></div>` : `<div class="note mt8">An unpruned node stores the whole chain on this device and keeps growing. 60 GB or more of free internal storage is recommended for an unpruned node — requirements grow as the blockchain grows. On a fresh installation Gabara Storage Saver is enabled by default and activates automatically after the first full synchronisation with the one-day profile (2,880 blocks, about one day; older proofs beyond that may be pruned; no network finality needed). You can switch to the seven-day profile (20,160 blocks) — or turn Storage Saver off — at any time in Node &amp; Storage → Storage → Storage retention profiles. The app warns below 30 / 20 / 10 / 5 GB free and stops gracefully below 5 GB (resuming above 8 GB). The mainnet network bundle (genesis, suites, epoch roots) is inside the APK; only normal peer syncing uses the network.</div>`}
    </div>`;
    if (nativeHas("importAppBackup") && fresh !== false) {
      body += `<div class="card mt12"><div class="card-h"><div class="card-ic">${icon("upload")}</div><h2>Restoring an existing installation?</h2></div><div class="note">Moving from another device, or from the test-signed build to the release-signed build? Restore the encrypted app backup (wallet, voter key and vote journal, settings). Available only while this installation has no existing wallet or used voter identity; journals are kept aside until you confirm the previous device is retired.</div><div class="rowf mt12"><button class="btn btn-soft" onclick="openImportBackupModal();overlayOnClose=()=>setTimeout(()=>{if(S.wizard.open)renderWizard()},0)">${icon("upload")}Restore from backup…</button></div></div>`;
    }
    body += `<div class="modal-foot"><button class="btn btn-ghost" id="wizSkipBtn" onclick="wizSkip()">Skip setup</button><span class="sp"></span><button class="btn btn-primary" id="wizStartBtn" onclick="wizNext()" ${abiOk === false ? "disabled" : ""}>Get started ${icon("chev-right")}</button></div>`;
  } else if (step === 1) {
    const inApp = nativeHas("permissionStatus");
    const notifOk = p ? p.notifications === true || p.notification_required === false : null;
    const battOk = p ? p.battery_exempt === true : null;
    const secOk = p ? p.device_secure === true : null;
    const guide = bgGuide(d ? d.manufacturer : "");
    const stChip = (ok, txtOk, txtBad) => (ok === true ? `<span class="chip ok">${icon("check", "sm")}${esc(txtOk)}</span>` : ok === false ? `<span class="chip warn">${esc(txtBad)}</span>` : `<span class="chip neutral">${inApp ? "checking…" : "in the app"}</span>`);
    body += head("shield", "Permissions & background settings", "Android keeps background apps alive best when notifications are allowed and battery optimisation is off for the app. Nothing here is required to continue, but these make 24/7 operation reliable.");
    body += `<div class="card"><div class="card-h"><div class="card-ic blue">${icon("bell")}</div><h2>Permissions to allow</h2></div>
      <div class="lrow"><div class="lr-ic neutral">${icon("bell")}</div><div class="lr-main"><div class="lr-t">Notifications</div><div class="lr-s">Shows the persistent status notification (node height, voter, thermal, storage) and keeps the foreground service visible on Android 13+.</div></div><div class="lr-right">${stChip(notifOk, "Allowed", "Not allowed")}<button class="btn btn-soft btn-sm" onclick="requestNotifications()" ${!inApp || notifOk === true ? "disabled" : ""}>Allow</button></div></div>
      <div class="lrow"><div class="lr-ic neutral">${icon("battery")}</div><div class="lr-main"><div class="lr-t">Battery optimisation exemption</div><div class="lr-s">Lets the node, voter, staking daemon and miner keep running with the screen off instead of being put to sleep by Android.</div></div><div class="lr-right">${stChip(battOk, "Exempt", "Optimised")}<button class="btn btn-soft btn-sm" onclick="requestBatteryExemption()" ${!inApp || battOk === true ? "disabled" : ""}>Allow</button></div></div>
      <div class="lrow"><div class="lr-ic neutral">${icon("lock")}</div><div class="lr-main"><div class="lr-t">Device screen lock</div><div class="lr-s">Needed to lock the dashboard when the device locks and for “Forgot access token?” recovery (PIN, pattern, password or biometric — works offline).</div></div><div class="lr-right">${stChip(secOk, "Set", "Not set")}<button class="btn btn-soft btn-sm" onclick="openSecuritySettings()" ${!inApp ? "disabled" : ""}>Open</button></div></div>
    </div>`;
    body += `<div class="card mt12"><div class="card-h"><div class="card-ic">${icon("check-circle")}</div><h2>Already handled automatically</h2></div>
      <div class="rows tight">
        ${krow("Foreground service", `<span class="ok">persistent notification + service</span> — keeps running when minimised, screen off or locked`)}
        ${krow("Wake &amp; Wi-Fi locks", `<span class="ok">held while the service runs</span> — CPU and Wi-Fi stay awake for the node`)}
        ${krow("After reboot", `<span class="ok">starts automatically</span> (skipped if you chose Stop All Services)`)}
        ${krow("Watchdog", `<span class="ok">every 15 minutes</span> — re-arms the service if Android or a battery manager drops it`)}
        ${krow("Network reconnection", `<span class="ok">monitored</span> — RPC and chain-stall checks restart a stuck node`)}
        ${krow("Thermal protection", `<span class="ok">active</span> — miner pauses at thermal status ≥ 3 or the battery limit; telemetry is recorded`)}
        ${krow("Low-storage protection", `<span class="ok">active</span> — graceful node stop below 5 GB free, resume above 8 GB`)}
      </div>
      <div class="note mt8">No other permissions are requested: no location, contacts, microphone or files access.</div>
    </div>`;
    body += `<div class="card mt12"><div class="card-h"><div class="card-ic amber">${icon("info")}</div><h2>Background reliability — ${esc(guide.name)}</h2></div><ol class="wiz-guide">${guide.steps.map((x) => `<li>${esc(x)}</li>`).join("")}</ol><div class="note mt8">Other manufacturers keep the same rules: battery optimisation off, allow background activity and no “sleeping apps” restriction. ${inApp ? "" : "Open the dashboard inside the Gabara Z0 Node app to apply the permission buttons."}</div></div>`;
    body += foot(true, "Next", "wizNext()", false);
  } else if (step === 2) {
    const ws = walletState();
    body += head("wallet", "Wallet", "A wallet is optional. Without one this device runs the node and finality voter only (voting-only mode) — the safest default if your funds stay on another device. You can change this later in Settings → Wallet security.");
    if (ws.exists) {
      body += `<div class="banner ok">${icon("check-circle")}<div class="bn-body"><b>A wallet already exists on this device</b> (mode: ${esc(ws.mode)}, ${ws.unlocked ? "unlocked" : "locked"}). Its keys and funds are untouched by this setup. Unlock or manage it on the Wallet tab after setup.</div></div>`;
      body += `<div class="rows tight mt12">${krow("Wallet file", "data/wallet/z0-wallet.json (encrypted, Argon2id + AES-256-GCM)")}${krow("Passphrase", "never stored — only held in memory while unlocked")}${krow("Recovery phrase", "shown once on the Wallet tab after unlocking")}</div>`;
      body += foot(true, "Next", "wizNext()", false);
    } else {
      const choice = S.wizard.wallet || "skip";
      body += `<button type="button" class="opt ${choice === "create" ? "on" : ""}" role="radio" aria-checked="${!!(choice === "create")}" onclick="wizWalletChoice('create')"><b>Create a new wallet on this device</b><span>Generates a fresh encrypted wallet with a 24-word recovery phrase that is shown once. You choose the passphrase (at least 8 characters).</span></button>
        <button type="button" class="opt ${choice === "import" ? "on" : ""}" role="radio" aria-checked="${!!(choice === "import")}" onclick="wizWalletChoice('import')"><b>Import an existing wallet</b><span>Restore from your 24-word recovery phrase (and birthday height if you know it). Restoring from a backup file is on the Wallet tab.</span></button>
        <button type="button" class="opt ${choice === "skip" ? "on" : ""}" role="radio" aria-checked="${!!(choice === "skip")}" onclick="wizWalletChoice('skip')"><b>Skip for now — voting-only</b><span>No wallet on this device. Recommended if you keep funds on another device. You can create or import a wallet later in Settings → Wallet security.</span></button>`;
      if (choice === "create") {
        body += `<div class="card mt12"><div class="card-h"><div class="card-ic">${icon("wallet")}</div><h2>New wallet passphrase</h2></div>
          <div class="frow"><div class="field"><label for="wzPass">Passphrase (at least 8 characters)</label><input id="wzPass" class="input" type="password" autocomplete="new-password" oninput="S.forms['wz.pass']=this.value" value="${esc(String(formOr("wz.pass", "")))}"></div><div class="field"><label for="wzPass2">Repeat passphrase</label><input id="wzPass2" class="input" type="password" autocomplete="new-password" oninput="S.forms['wz.pass2']=this.value" value="${esc(String(formOr("wz.pass2", "")))}"></div></div>
          <div class="rowf mt12"><button class="btn btn-primary" id="wizCreateBtn" onclick="wizCreateWallet()">${icon("wallet")}Create wallet</button></div>
          <div class="note mt8">The wallet stays locked until you unlock it with the passphrase. It is never written to disk in plaintext and never logged.</div>
        </div>`;
      } else if (choice === "import") {
        body += `<div class="card mt12"><div class="card-h"><div class="card-ic">${icon("rotate-ccw")}</div><h2>Import with recovery phrase</h2></div>
          <div class="field"><label for="wzPhrase">24-word recovery phrase</label><textarea id="wzPhrase" class="input mono" rows="2" autocomplete="off" spellcheck="false" oninput="S.forms['wz.phrase']=this.value">${esc(String(formOr("wz.phrase", "")))}</textarea></div>
          <div class="frow3 mt12"><div class="field"><label for="wzIpass">New passphrase (at least 8 characters)</label><input id="wzIpass" class="input" type="password" autocomplete="new-password" oninput="S.forms['wz.ippass']=this.value" value="${esc(String(formOr("wz.ippass", "")))}"></div><div class="field"><label for="wzBirthday">Birthday height (optional)</label><input id="wzBirthday" class="input" inputmode="numeric" placeholder="0 = genesis" oninput="S.forms['wz.birthday']=this.value" value="${esc(String(formOr("wz.birthday", "")))}"></div></div>
          <div class="rowf mt12"><button class="btn btn-primary" id="wizImportBtn" onclick="wizImportWallet()">${icon("rotate-ccw")}Import wallet</button></div>
          <div class="note mt8">The phrase stays on this device and is wiped from the form after the import. A wrong phrase simply fails to restore; nothing is sent anywhere.</div>
        </div>`;
      } else {
        body += `<div class="note mt12">Voting-only keeps the node and finality voter running with their own voter key and no wallet file on this device.</div>`;
      }
      body += foot(true, "Next", "wizNext()", false);
    }
  } else if (step === 3) {
    const lock = S.appLock && S.appLock.lock_on_screen_off === false ? false : true;
    const ds = p ? p.device_secure === true : null;
    body += head("key", "Dashboard security", "The dashboard is reachable only on this device (127.0.0.1) and needs a per-device access token. You stay signed in on this device — no token typing every time the app opens.");
    body += `<div class="card"><div class="card-h"><div class="card-ic">${icon("key")}</div><h2>Access token</h2></div>${tokenBlock(true)}</div>`;
    body += `<div class="card mt12"><div class="card-h"><div class="card-ic blue">${icon("lock")}</div><h2>Device lock protection</h2></div>
      <div class="lrow wrap"><div class="lr-ic neutral">${icon("lock")}</div><div class="lr-main"><div class="lr-t">Lock the dashboard when the device locks or the app is left</div><div class="lr-s">Screen off, device locked, or the app is left (Home / Recents / another app): the dashboard is covered and its rendering and polling pause. Returning from an app-launched system prompt (file picker, screen-lock confirmation, Settings or permission dialog) asks for your device lock again; the Node screen and QR scanner return without an extra lock. Turning this switch off disables all of this. The node, staking, voting and mining services keep running.</div></div><div class="lr-right"><button class="switch ${lock ? "on" : ""}" role="switch" aria-checked="${lock}" aria-label="Lock dashboard when the device locks or the app is left" onclick="toggleAppLock()"></button></div></div>
      <div class="rows tight mt8">${krow("Device screen lock", ds === true ? `<span class="ok">set</span> — unlock with your PIN, pattern, password or biometric` : ds === false ? `<span class="warn">not set</span> — add one in Android Settings to use device authentication` : `<span class="mut">checked inside the app</span>`)}${krow("Separate from the wallet", "Dashboard access and the wallet passphrase are independent; regenerating the token never touches funds, keys, bonds or the voter")}${krow("Forgot access token?", "Tap “Forgot access token?” on the sign-in screen and confirm your device PIN, password or biometric — it works offline")}${krow("Never exposed", "Tokens are never written to the dashboard's own logs, URLs or release files and are redacted from any log text the UI or APIs return; they stay in app-private storage")}</div>
    </div>`;
    body += foot(true, "Next", "wizNext()", false);
  } else {
    const svc = S.wizard.svc || { node: true, miner: false };
    const m = s.miner || {};
    const mcfg = (m.config && typeof m.config === "object" ? m.config : null) || {};
    const minerCfgOk = !!(mcfg && mcfg.address);
    const profile = wizProfile();
    body += head("power", "Services", "Choose what should run on this device. Everything can be changed later; staking and automatic attestations are never started by the wizard.");
    body += `<div class="card"><div class="card-h"><div class="card-ic">${icon("power")}</div><h2>What starts</h2></div>
      <div class="lrow"><div class="lr-ic neutral">${icon("server")}</div><div class="lr-main"><div class="lr-t">Z0 node &amp; finality voter ${n.running ? `<span class="chip ok">${icon("check", "sm")}Running</span>` : `<span class="chip neutral">Stopped</span>`}</div><div class="lr-s">Recommended. Keeps the chain synced and votes with this device's voter key and vote journal (existing identity preserved).</div></div><div class="lr-right"><button class="switch ${svc.node ? "on" : ""}" role="switch" aria-checked="${!!svc.node}" aria-label="Start the Z0 node and finality voter" onclick="wizToggleSvc('node')"></button></div></div>
      <div class="lrow"><div class="lr-ic neutral">${icon("activity")}</div><div class="lr-main"><div class="lr-t">Dashboard</div><div class="lr-s">Always on while the node service runs — loopback only (127.0.0.1:8080).</div></div><div class="lr-right"><span class="chip ok">${icon("check", "sm")}On</span></div></div>
      <div class="lrow"><div class="lr-ic neutral">${icon("layers")}</div><div class="lr-main"><div class="lr-t">Wallet, staking &amp; automatic attestations</div><div class="lr-s">Optional. Needs a funded wallet and your explicit opt-in. Set it up on the Staking &amp; Voting page after setup — the wizard never starts the staking daemon.</div></div><div class="lr-right"><span class="chip neutral">Set up later</span></div></div>
      <div class="lrow"><div class="lr-ic neutral">${icon("hammer")}</div><div class="lr-main"><div class="lr-t">Pool miner (optional, off by default) ${m.running ? `<span class="chip ok">${icon("check", "sm")}Running</span>` : ""}</div><div class="lr-s">Official z0-miner on the CPU. Pauses automatically at thermal status ≥ 3, above the battery temperature limit, or when not charging (if charging-only). ${minerCfgOk ? "Reward address configured." : "<b>No reward address configured</b> — add one on the Mining page; mining will not start until then."}</div></div><div class="lr-right"><button class="switch ${svc.miner ? "on" : ""}" role="switch" aria-checked="${!!svc.miner}" aria-label="Start the optional pool miner" onclick="wizToggleSvc('miner')"></button></div></div>
    </div>`;
    body += `<div class="rows tight mt12">${krow("Node &amp; voter", n.running ? "already running" : svc.node ? "will be started" : "left stopped")}${krow("Mining", svc.miner ? (minerCfgOk ? (m.running ? "already running" : "will be started") : "needs a reward address first — not started") : "off")}${krow("Setup profile", esc(profile))}</div>`;
    body += foot(true, "Finish setup", "wizFinish()", false);
  }

  // rc11: keep the same modal element across re-renders so its entrance animation is not
  // replayed (the old innerHTML rebuild on every status poll caused the flicker).
  if (existing) {
    existing.innerHTML = body;
    existing.scrollTop = prevScroll;
  } else {
    o.innerHTML = `<div class="overlay"><div class="modal wide wiz-modal" role="dialog" aria-modal="true" aria-label="First-time setup">${body}</div></div>`;
  }
  overlaySensitive = false;
  setSensitiveScreen(false);
  overlayKind = "wizard";
  document.documentElement.style.overflow = "hidden";
  overlayOnClose = null;
}
function wizNext() {
  if (S.wizard.step < WIZ_STEPS.length - 1) {
    S.wizard.step++;
    wizardProgressSave();
    renderWizard();
  }
}
function wizBack() {
  if (S.wizard.step > 0) {
    S.wizard.step--;
    wizardProgressSave();
    renderWizard();
  }
}
async function wizSkip() {
  const ok = await confirmDlg({ title: "Skip setup", icon: "info", body: "Skip the first-time setup? You can run it again any time from Settings → Advanced → Run setup wizard.", confirmText: "Skip setup", cancelText: "Continue setup" });
  if (!ok) {
    setTimeout(() => { if (S.wizard.open && overlayKind === null) renderWizard(); }, 0);
    return;
  }
  try {
    await postJ("/api/onboarding", { profile: "node-voter" });
  } catch (e) {}
  S.wizard.completed = true;
  wizardProgressSave();
  S.wizard.open = false;
  closeWizard();
  toast("Setup skipped — you can run it again in Settings → Advanced", "ok", 2600);
}
async function wizFinish() {
  try {
    const ws = walletState();
    const svc = S.wizard.svc || {};
    const profile = wizProfile();
    const payload = { profile };
    if (!ws.exists) payload.wallet_mode = "voting-only";
    else if (S.wizard.walletCreated) payload.wallet_mode = "full";
    await postJ("/api/onboarding", payload);
    const n = (S.status && S.status.node) || {};
    const m = (S.status && S.status.miner) || {};
    if (svc.node && !n.running) {
      try {
        await postJ("/api/control", { action: "start" });
      } catch (e) {}
    }
    if (svc.miner && m.config && m.config.address && !m.running) {
      try {
        await postJ("/api/control", { action: "miner-start" });
      } catch (e) {}
    }
    S.wizard.completed = true;
    wizardProgressSave();
    S.wizard.open = false;
    closeWizard();
    toast("Setup complete — profile: " + profile, "ok", 2800);
    await refreshStatus(true);
    openTab(ws.exists || S.wizard.walletCreated ? "wallet" : "overview");
  } catch (e) {
    toast(e.message, "bad");
  }
}

/* ------------------------------------------------------------------------------------------------
   20b. v3.2.0: live locked-wallet snapshot, automatic staking, wallet notifications, forecast v2
   ------------------------------------------------------------------------------------------------ */
/* Exact atom -> decimal Z0 text: integer string math only (no floating point rounding), trailing
   zeros trimmed, at most 8 decimals, no thousands separators: 4329800000 -> "43.298 Z0",
   10999999999 -> "109.99999999 Z0", 0 -> "0 Z0". Null/undefined/invalid -> "—". */
function atomsDecimalText(atoms) {
  if (atoms == null || atoms === "") return null;
  let s;
  if (typeof atoms === "bigint") s = atoms.toString();
  else if (typeof atoms === "number") {
    if (!isFinite(atoms) || Math.floor(atoms) !== atoms) return null;
    s = String(atoms);
    if (/e/i.test(s)) {
      try {
        s = BigInt(atoms).toString();
      } catch (e) {
        return null;
      }
    }
  } else if (typeof atoms === "string") s = atoms.trim();
  else return null;
  if (!/^-?\d+$/.test(s)) return null;
  let neg = s.charAt(0) === "-";
  if (neg) s = s.slice(1);
  s = s.replace(/^0+(?=\d)/, "");
  let whole, frac;
  if (s.length <= 8) {
    whole = "0";
    frac = s.padStart(8, "0");
  } else {
    whole = s.slice(0, s.length - 8);
    frac = s.slice(-8);
  }
  frac = frac.replace(/0+$/, "");
  const out = whole + (frac ? "." + frac : "");
  return (neg && out !== "0" ? "-" : "") + out;
}
function fmtAtomsZ0(atoms) {
  const t = atomsDecimalText(atoms);
  return t == null ? "—" : t + " Z0";
}
/* Exact decimal Z0 string -> atoms (up to 8 decimals); null when the text is not a valid amount. */
function z0ToAtomsExact(z0) {
  const t = String(z0 == null ? "" : z0).trim();
  const m = /^(\d+)(?:\.(\d{0,8}))?$/.exec(t);
  if (!m) return null;
  const whole = m[1].replace(/^0+(?=\d)/, "");
  if (whole.length > 8) return null;
  const frac = ((m[2] || "") + "00000000").slice(0, 8);
  const n = Number(whole) * 1e8 + Number(frac);
  return Number.isSafeInteger(n) ? n : null;
}
function snapNum(v) {
  if (typeof v === "number") return isFinite(v) ? v : null;
  if (typeof v === "string" && v.trim() !== "" && isFinite(Number(v))) return Number(v);
  return null;
}
/* Atom fields stay in their exact integer form (number or digit string) for fmtAtomsZ0. */
function snapAtoms(v) {
  return v != null && v !== "" && atomsDecimalText(v) != null ? v : null;
}
/* Tolerant GET for the optional v3.2.0 endpoints: 404 / non-JSON / network errors return null and
   never throw, log or reject (existing fixture selftests run against backends without them). */
async function softGet(path) {
  try {
    const r = await fetch(path, { method: "GET" });
    if (!r || r.status === 401 || !r.ok) return null;
    let j = null;
    try {
      j = await r.json();
    } catch (e) {
      return null;
    }
    return j && typeof j === "object" ? j : null;
  } catch (e) {
    return null;
  }
}
function watchStatus() {
  return S.watch && typeof S.watch === "object" ? S.watch : { watch: false };
}
function autoStatus() {
  const a = S.auto && typeof S.auto === "object" ? S.auto : {};
  return Object.assign({}, a, {
    auto: a.auto === true,
    auto_state: a.auto_state != null ? String(a.auto_state) : "",
    history: Array.isArray(a.history) ? a.history : [],
    pending: a.pending && typeof a.pending === "object" ? a.pending : null,
    approval_required: a.approval_required === true,
  });
}
function alertsStatus() {
  const a = S.alerts && typeof S.alerts === "object" ? S.alerts : {};
  return Object.assign({}, a, {
    notifications: a.notifications === true,
    permission: a.permission != null ? String(a.permission) : "",
    system_blocked: a.system_blocked === true,
    history: Array.isArray(a.history) ? a.history : [],
    // v3.2.0 Phase 2 additions (all optional; an older backend or fixture without them renders
    // as before: no categories object means every category is on, counters default to null/0).
    categories: a.categories && typeof a.categories === "object" && !Array.isArray(a.categories) ? a.categories : {},
    acked_seq: snapNum(a.acked_seq),
    outbox_seq: snapNum(a.outbox_seq),
    pending: snapNum(a.pending),
    last_event_at: snapNum(a.last_event_at),
    baseline_pending: a.baseline_pending === true,
    monitor_state: a.monitor_state != null ? String(a.monitor_state) : "",
  });
}
/* Fetch the optional v3.2.0 status objects once per status refresh. Missing endpoints fall back
   to {watch:false,...} / off / empty history. Returns true when any stored object changed. */
async function refreshAuxStatus(statusObj) {
  const st = statusObj && typeof statusObj === "object" ? statusObj : S.status || {};
  let w = null, a = null, al = null, sf = null;
  try {
    const res = await Promise.all([softGet("/api/watch/status"), softGet("/api/autostake/status"), softGet("/api/alerts/status"), softGet("/api/storage/forecast")]);
    w = res[0];
    a = res[1];
    al = res[2];
    sf = res[3];
  } catch (e) {}
  const embW = st.watch && typeof st.watch === "object" && !Array.isArray(st.watch) ? st.watch : null;
  const embA = (st.autostake && typeof st.autostake === "object" ? st.autostake : null) || (st.auto_stake && typeof st.auto_stake === "object" && !Array.isArray(st.auto_stake) ? st.auto_stake : null);
  const embAl = st.alerts && typeof st.alerts === "object" && !Array.isArray(st.alerts) ? st.alerts : null;
  const nextW = w || embW || { watch: false };
  const nextA = a || embA || { auto: false, auto_state: "off", history: [] };
  const nextAl = al || embAl || { notifications: false, history: [] };
  const nextSf = sf && typeof sf === "object" ? sf : null;
  const before = JSON.stringify([S.watch, S.auto, S.alerts, S.storageForecast]);
  S.watch = nextW;
  S.auto = nextA;
  S.alerts = nextAl;
  S.storageForecast = nextSf;
  return before !== JSON.stringify([S.watch, S.auto, S.alerts, S.storageForecast]);
}
function toastApiErr(e, fallback) {
  const msg = String((e && e.message) || "");
  if ((e && e.code === "http_404") || /Unexpected response|\(404\)|http_404|not found/i.test(msg)) toast("Not available in this preview", "info", 3000);
  else toast(msg || fallback || "Request failed", "bad");
}
function snapIndTone(ind) {
  const s = String(ind || "").toLowerCase();
  return s === "green" ? "ok" : s === "yellow" || s === "amber" ? "warn" : "bad";
}
function snapIndicatorText(ind) {
  const t = snapIndTone(ind);
  return t === "ok" ? "Green — Live" : t === "warn" ? "Yellow — Catching up or cached" : "Red — Failed or disconnected";
}
function snapStateLabel(state) {
  const s = String(state || "").toLowerCase();
  return s === "live" ? "Live" : s === "stale" ? "Stale" : s === "cached" ? "Cached" : "Unavailable";
}
/* Spending lock: the watch snapshot's spending_locked flag when reported, otherwise the wallet's
   unlocked state. Without a full local wallet spending is always locked. */
function spendingLockedNow() {
  const ws = walletState();
  if (ws.mode !== "full" || !ws.exists) return true;
  const w = S.watch && typeof S.watch === "object" ? S.watch : null;
  if (w && typeof w.spending_locked === "boolean") return w.spending_locked;
  return !ws.unlocked;
}
function spendLockStateText() {
  return "Spending: " + (spendingLockedNow() ? "Locked" : "Unlocked");
}
function eyeStateTextNow() {
  return walletEyeState() === "unlocked" ? "Eye open" : "Eye closed — spending locked";
}
/* ONE snapshot object for Overview, Wallet, Staking and Rewards. With live balances while locked
   enabled (watch === true) every field comes from /api/watch/status; stale or unavailable states
   never present numbers as live ("—"). With monitoring off the original wallet-held display is
   kept (live while unlocked, the cached snapshot while locked). */
function balanceSnapshot() {
  const ws = walletState();
  const h = holdings();
  const w = watchStatus();
  const watching = w.watch === true;
  const connected = !!S.connected;
  const hasWallet = ws.mode !== "voting-only" && ws.exists;
  if (watching) {
    const st0 = String(w.balance_state || "").toLowerCase();
    let state = st0 === "live" || st0 === "stale" || st0 === "cached" ? st0 : "unavailable";
    const ind0 = String(w.indicator || "").toLowerCase();
    let ind = ind0 === "green" || ind0 === "yellow" || ind0 === "red" ? ind0 : state === "live" ? "green" : state === "unavailable" ? "red" : "yellow";
    if (!connected) {
      if (state === "live") state = "unavailable";
      ind = "red";
    }
    const live = connected && state === "live" && ind === "green";
    return {
      watch: true,
      connected,
      hasWallet,
      state,
      stateLabel: snapStateLabel(state),
      indicator: ind,
      indicatorText: snapIndicatorText(ind),
      tone: snapIndTone(ind),
      live,
      statusText: String(w.status_text || ""),
      staleReason: String(w.stale_reason || ""),
      eyeOpen: w.eye_open === true && live && w.spending_locked !== true && w.screen_locked !== true,
      spendingLocked: typeof w.spending_locked === "boolean" ? w.spending_locked : !ws.unlocked,
      screenLocked: w.screen_locked === true,
      spendable: live ? snapAtoms(w.spendable_atoms) : null,
      immature: live ? snapAtoms(w.immature_atoms) : null,
      bonded: live ? snapAtoms(w.bonded_atoms) : null,
      total: live ? snapAtoms(w.total_atoms) : null,
      bondCount: live ? snapNum(w.bond_count) : null,
      pendingChange: live ? snapAtoms(w.pending_change_atoms) : null,
      pendingOut: live ? snapAtoms(w.pending_out_atoms) : null,
      deposits: live ? snapAtoms(w.deposits_atoms) : null,
      miningRewards: live ? snapAtoms(w.mining_rewards_atoms) : null,
      stakingRewards: live ? snapAtoms(w.staking_rewards_atoms) : null,
      scanHeight: snapNum(w.scan_height),
      nodeHeight: snapNum(w.node_height),
      fields: Array.isArray(w.fields) ? w.fields : [],
      lastSuccessAt: snapNum(w.last_success_at),
      source: "watch",
    };
  }
  const sy = walletSyncInfo(ws);
  const extraLive = !!S.extra.balance && ws.unlocked && !vjBalanceCached(ws);
  let state, ind;
  if (!connected) {
    state = "unavailable";
    ind = "red";
  } else if (!hasWallet) {
    state = "unavailable";
    ind = "red";
  } else if (sy.errorActive) {
    state = "stale";
    ind = "red";
  } else if (sy.stale) {
    state = "stale";
    ind = "yellow";
  } else if (extraLive || (ws.unlocked && h.b)) {
    state = "live";
    ind = "green";
  } else if (h.b) {
    state = "cached";
    ind = "yellow";
  } else {
    state = "unavailable";
    ind = "red";
  }
  const showVals = state === "live" || state === "cached";
  const b = h.b || {};
  const byRole = b.by_role && typeof b.by_role === "object" ? b.by_role : null;
  const scanHeight = sy.height != null ? sy.height : snapNum(b.height);
  const nh = S.status && S.status.node && typeof S.status.node === "object" ? snapNum(S.status.node.height) : null;
  const nodeHeight = sy.nodeHeight != null ? sy.nodeHeight : nh;
  const statusText = state === "live"
    ? "Wallet unlocked — balance from the wallet session"
    : state === "cached"
      ? "Cached snapshot — live balances while locked are off"
      : state === "stale"
        ? sy.staleReason || sy.error || (sy.errorActive ? "Wallet synchronization error" : "Wallet balance may be stale")
        : !connected
          ? "Connection to the dashboard lost"
          : !hasWallet
            ? "No wallet on this device"
            : "No balance available yet";
  return {
    watch: false,
    connected,
    hasWallet,
    state,
    stateLabel: snapStateLabel(state),
    indicator: ind,
    indicatorText: snapIndicatorText(ind),
    tone: snapIndTone(ind),
    live: state === "live",
    statusText,
    staleReason: sy.staleReason || "",
    eyeOpen: walletEyeState() === "unlocked" && state === "live",
    spendingLocked: spendingLockedNow(),
    screenLocked: false,
    spendable: showVals ? snapAtoms(h.spendable) : null,
    immature: showVals ? snapAtoms(h.immature) : null,
    bonded: showVals ? snapAtoms(h.bonded) : null,
    total: showVals ? snapAtoms(h.total) : null,
    bondCount: showVals ? (S.bonds && S.bonds.count != null ? S.bonds.count : snapNum(b.bond_count)) : null,
    pendingChange: showVals ? snapAtoms(b.pending_change != null ? b.pending_change : b.pending_change_atoms) : null,
    pendingOut: showVals ? snapAtoms(h.pendingOut) : null,
    deposits: showVals ? snapAtoms(b.deposits) : null,
    miningRewards: showVals && byRole ? snapAtoms(byRole.miner) : null,
    stakingRewards: showVals && byRole ? snapAtoms(byRole.staking) : null,
    scanHeight,
    nodeHeight,
    fields: [],
    lastSuccessAt: sy.lastOk != null ? sy.lastOk : null,
    source: "wallet",
  };
}
function snapItem(label, id, val) {
  return `<div class="snap-item"><span class="snap-k">${esc(label)}</span><span class="snap-v tnum" id="${id}">${esc(val)}</span></div>`;
}
function snapStateChip(id, snap) {
  return `<span class="chip ${snap.tone}" id="${id}">${esc(snap.stateLabel)}</span>`;
}
function snapIndicatorSpan(id, snap) {
  return `<span class="snap-ind ${snap.tone}" id="${id}">${esc(snap.indicatorText)}</span>`;
}
function fieldSourceLabel(src) {
  const raw = src == null ? "" : String(src).trim();
  const k = raw.toLowerCase().replace(/[\s-]+/g, "_");
  if (!k) return "unavailable";
  if (/unavail|missing|not_available|unknown|unreadable|incoming/.test(k)) return "unavailable";
  if (/full/.test(k)) return "full view key";
  if (/verified|read|separate|rpc|bond|attest|source|ledger/.test(k)) return "separately verified read-only source";
  return raw;
}
function fieldSourcesHtml(snap) {
  const list = Array.isArray(snap.fields) ? snap.fields : [];
  if (!list.length) {
    return `<div class="snap-sources" id="wFieldSources"><div class="snap-src-k">Field sources</div><div class="note">${snap.watch ? "No field sources reported by the read-only monitor." : "Live balances while locked are off — values come from the wallet session."}</div></div>`;
  }
  const rows = list
    .map((f) => {
      // Accepts {field, source} objects (API contract) and [field, source] pairs (watch JSON).
      let field = "";
      let raw = "";
      if (Array.isArray(f)) {
        field = f[0] == null ? "" : String(f[0]);
        raw = f[1] == null ? "" : String(f[1]);
      } else if (f && typeof f === "object") {
        const fv = f.field != null ? f.field : f.name;
        const sv = f.source != null ? f.source : f.src;
        field = fv == null ? "" : String(fv);
        raw = sv == null ? "" : String(sv);
      } else {
        field = String(f == null ? "" : f);
      }
      const lab = fieldSourceLabel(raw);
      const tone = lab === "full view key" ? "ok" : lab === "unavailable" ? "bad" : "blue";
      return `<li data-field="${esc(field)}" data-source="${esc(raw)}"><span class="snap-src-f">${esc(field || "—")}</span><span class="chip ${tone}">${esc(lab)}</span></li>`;
    })
    .join("");
  return `<div class="snap-sources" id="wFieldSources"><div class="snap-src-k">Field sources</div><ul>${rows}</ul></div>`;
}
/* Overview snapshot card: exact spendable/total, balance state, indicator and watch status text. */
function overviewSnapshotHtml() {
  const snap = balanceSnapshot();
  return `<div class="card snap-card mt12" id="ovSnapshot" aria-label="Live wallet snapshot">
    <div class="card-h"><div class="card-ic blue">${icon("eye")}</div><h2>Wallet Balance Snapshot</h2><span class="sp"></span>${snapStateChip("ovBalanceState", snap)}${snapIndicatorSpan("ovIndicator", snap)}<span class="as-lock" id="spendLockState">${esc(spendLockStateText())}</span></div>
    <div class="snap-grid">
      ${snapItem("Spendable (exact)", "ovSpendableExact", fmtAtomsZ0(snap.spendable))}
      ${snapItem("Total (exact)", "ovTotalExact", fmtAtomsZ0(snap.total))}
    </div>
    <div class="note mt8" id="ovWatchStatus">${esc(snap.statusText || "—")}</div>
  </div>`;
}
/* Wallet snapshot card: every exact field, pending change kept separate from spendable, bond
   count, heights and the per-field source list of the read-only watch snapshot. */
function walletSnapshotHtml() {
  const snap = balanceSnapshot();
  const bondTxt = snap.bondCount != null ? snap.bondCount + " active bond" + (snap.bondCount === 1 ? "" : "s") : "—";
  return `<div class="card snap-card mt12" id="wSnapshot" aria-label="Wallet balance snapshot">
    <div class="card-h"><div class="card-ic blue">${icon("eye")}</div><h2>Balance Snapshot</h2><span class="sp"></span>${snapStateChip("wBalanceState", snap)}${snapIndicatorSpan("wIndicator", snap)}<span class="as-lock" id="spendLockState">${esc(spendLockStateText())}</span></div>
    <div class="snap-grid">
      ${snapItem("Spendable (exact)", "wSpendableExact", fmtAtomsZ0(snap.spendable))}
      ${snapItem("Immature (exact)", "wImmatureExact", fmtAtomsZ0(snap.immature))}
      ${snapItem("Bonded (exact)", "wBondedExact", fmtAtomsZ0(snap.bonded))}
      ${snapItem("Total (exact)", "wTotalExact", fmtAtomsZ0(snap.total))}
      ${snapItem("Pending change", "wPendingChangeExact", fmtAtomsZ0(snap.pendingChange))}
      ${snapItem("Pending out", "wPendingOutExact", fmtAtomsZ0(snap.pendingOut))}
      ${snapItem("Bonds", "wBondCount", bondTxt)}
      ${snapItem("Deposits", "wDeposits", fmtAtomsZ0(snap.deposits))}
      ${snapItem("Mining rewards", "wMiningRewards", fmtAtomsZ0(snap.miningRewards))}
      ${snapItem("Staking rewards", "wStakingRewards", fmtAtomsZ0(snap.stakingRewards))}
      ${snapItem("Scan height", "wScanHeight", snap.scanHeight != null ? String(snap.scanHeight) : "—")}
      ${snapItem("Node height", "wNodeHeight", snap.nodeHeight != null ? String(snap.nodeHeight) : "—")}
    </div>
    <div class="note mt8" id="wStatusText">${esc(snap.statusText || "—")}</div>
    ${snap.staleReason && snap.state !== "live" ? `<div class="note mt8" id="wStaleReason">${esc(snap.staleReason)}</div>` : ""}
    ${fieldSourcesHtml(snap)}
  </div>`;
}
/* Rewards view summary strip: the same snapshot object as Overview and Wallet. */
function rewardsSnapshotHtml() {
  const snap = balanceSnapshot();
  return `<div class="card snap-card snap-strip mt12" id="rwSnapshot" aria-label="Wallet balance snapshot">
    <div class="card-h"><div class="card-ic blue">${icon("eye")}</div><h2>Balance Snapshot</h2><span class="sp"></span>${snapStateChip("rwBalanceState", snap)}${snapIndicatorSpan("rwIndicator", snap)}</div>
    <div class="snap-grid">
      ${snapItem("Spendable (exact)", "rwSpendableExact", fmtAtomsZ0(snap.spendable))}
      ${snapItem("Total (exact)", "rwTotalExact", fmtAtomsZ0(snap.total))}
    </div>
    <div class="note mt8">Rewards are subsets of the total snapshot and are not added again.</div>
  </div>`;
}
function walletLockStripHtml() {
  return `<div class="rowf mt8" id="walletLockStrip"><span class="as-lock" id="spendLockState">${esc(spendLockStateText())}</span><span class="hero-eye-text" id="eyeStateText" role="status">${esc(eyeStateTextNow())}</span></div>`;
}
/* Watch-mode wallet sync line: a locked wallet with a fresh canonical full-view scan reads Live
   (green) instead of "Cached balance"; stale yellow, failed/disconnected or unavailable red. */
function watchSyncBannerHtml(ws, w) {
  const snap = balanceSnapshot();
  const lastTxt = w.last_success_at ? fmtAgo(w.last_success_at) + " (" + fmtDateTime(w.last_success_at) + ")" : "never";
  const hts = (snap.scanHeight != null ? "scan height " + fmtN(snap.scanHeight) : "scan height —") + (snap.nodeHeight != null ? " / node height " + fmtN(snap.nodeHeight) : "");
  const txt = snap.statusText || snap.staleReason || "";
  const tone = snap.tone;
  const chipCls = tone === "ok" ? "ok" : tone === "warn" ? "warn" : "bad";
  let word, sync, tail;
  if (tone === "ok" && snap.state === "live") {
    word = "Live";
    sync = "live";
    tail = "Live balance from the read-only full view key · " + hts;
  } else if (snap.state === "stale" && tone !== "bad") {
    word = "Catching up — stale";
    sync = "stale";
    tail = "Balance stale — catching up" + (txt ? ": " + txt : "") + " · " + hts;
  } else if (snap.state === "cached" && tone !== "bad") {
    word = "Cached balance";
    sync = "cached";
    tail = "Cached snapshot" + (txt ? ": " + txt : "") + " · last successful live scan " + lastTxt;
  } else if (snap.state === "unavailable") {
    word = "Unavailable — failed or disconnected";
    sync = "unavailable";
    tail = (txt || "the live balance is not available") + " · " + hts;
  } else {
    word = "Disconnected or failed";
    sync = "failed";
    tail = (txt || "the live balance failed or the node is disconnected") + " · " + hts;
  }
  return `<div class="rowf mt8" id="walletSyncStatus" data-sync="${sync}" data-watch-state="${esc(snap.state)}"><span class="chip ${chipCls}">${icon(tone === "ok" ? "check" : tone === "warn" ? "refresh" : "alert")}${esc(word)}</span><span class="note">${esc(tail)} · last successful scan <b id="walletLastSync">${esc(lastTxt)}</b></span></div>`;
}

/* ---- Automatic staking (approval path: nothing is ever signed while spending is locked) ---- */
const AUTO_STATE_LABELS = {
  off: "Off",
  waiting: "Waiting",
  paused: "Paused",
  approval: "Approval required",
  pending: "Pending",
  confirmed: "Confirmed",
  failed: "Failed",
  // Phase 3 additive sub-states (never reported by older backends/fixtures). The #asState chip
  // keeps the coarse engine prefix (Pending) so state-name readers stay compatible; the
  // #asUnresolved block carries the precise sub-state label and the recovery actions. A manual
  // conflict maps to the existing "paused" key (warn tone) with its own #asUnresolved label.
  prep_paid: "Pending — prep paid, bond missing",
  unknown: "Pending — outcome unknown",
  dismissed: "Dismissed",
  late_bond: "Late bond",
};
/* Precise state labels for the #asUnresolved recovery block (Phase 3 only). */
const AUTO_UNRESOLVED_LABELS = {
  conflict: "Manual conflict — review",
  prep_paid: "Prep paid — bond missing",
  unknown: "Outcome unknown — reconcile",
  submitting: "Submitting — awaiting broadcast",
  broadcast: "Broadcasting — awaiting confirmation",
  pending: "Pending confirmation",
  confirmed: "Confirmed",
  failed: "Failed",
  cancelled: "Cancelled",
  stopped: "Stopped",
};
const AUTO_UNRESOLVED_ACTION_KEYS = ["submitting", "broadcast", "pending", "unknown", "prep_paid", "conflict"];
function autoStateKey(a) {
  a = a || autoStatus();
  const raw = String(a.auto_state || "").toLowerCase().trim();
  const pend = a.pending && typeof a.pending === "object" ? a.pending : null;
  const ap = a.approval && typeof a.approval === "object" && !Array.isArray(a.approval) ? a.approval : null;
  const pstate = String((pend && pend.state) || a.pending_state || "").toLowerCase().trim();
  const phase = String(a.approval_phase || (ap && ap.phase) || "").toLowerCase().trim();
  const conflictText = !!((pend && pend.conflict != null && pend.conflict !== "") || (ap && ap.conflict != null && ap.conflict !== "") || (typeof a.conflict === "string" && a.conflict.trim() !== "") || (ap && String(ap.reason || "").toLowerCase() === "manual_conflict"));
  const inFlight = pstate === "pending" || pstate === "unknown" || pstate === "prep_paid" || phase === "pending" || phase === "unknown" || phase === "prep_paid_bond_missing" || phase === "broadcast" || phase === "submitting";
  // Phase 3 additive sub-states (only when the backend reports a pending intent / approval phase).
  // A manual conflict is surfaced as a paused/warn state (the #asUnresolved block shows the
  // precise "Manual conflict — review" label and the conflict text).
  if (conflictText && inFlight) return "paused";
  if (phase === "prep_paid_bond_missing" || pstate === "prep_paid" || (ap && ap.prep_paid_bond_missing === true) || a.prep_paid_bond_missing === true) return "prep_paid";
  if (pstate === "unknown" || phase === "unknown") return "unknown";
  if (AUTO_STATE_LABELS[raw] && raw !== "pending") return raw;
  // Submitting / approved / broadcast / pending all stay "pending" (in flight, awaiting an outcome).
  if (inFlight || raw === "pending") return "pending";
  const lab = String(a.state_label || "").toLowerCase().trim();
  for (const k in AUTO_STATE_LABELS) if (AUTO_STATE_LABELS[k].toLowerCase() === lab) return k;
  if (a.auto !== true) return "off";
  if (a.approval_required === true) return "approval";
  if (a.pending) return "approval";
  return "waiting";
}
function autoStateLabel(a) {
  return AUTO_STATE_LABELS[autoStateKey(a)] || "Off";
}
function autoStateTone(k) {
  return k === "confirmed" ? "ok" : k === "failed" ? "bad" : k === "approval" || k === "paused" || k === "conflict" || k === "prep_paid" || k === "unknown" ? "warn" : k === "pending" || k === "waiting" ? "blue" : "neutral";
}
/* A queued proposal awaits approval when the pending intent is still Proposed (or carries no
   sub-state). An already approved/broadcast/confirmed pending intent is NOT awaiting approval. */
function autoPendingAwaitingApproval(a) {
  if (!a || !a.pending || typeof a.pending !== "object") return false;
  const ps = String(a.pending.state || "").toLowerCase();
  return ps === "" || ps === "proposed";
}
function autoNeedsApproval(a) {
  a = a || autoStatus();
  const pend = a.pending && typeof a.pending === "object" ? a.pending : null;
  const ap = a.approval && typeof a.approval === "object" && !Array.isArray(a.approval) ? a.approval : null;
  const pstate = String((pend && pend.state) || a.pending_state || "").toLowerCase().trim();
  const phase = String(a.approval_phase || (ap && ap.phase) || "").toLowerCase().trim();
  // Phase 3: ONLY a Proposed proposal awaits the owner's approval. An in-flight, unresolved or
  // decided intent (submitting/broadcast/pending/unknown/prep_paid/conflict/confirmed/failed/...)
  // never shows the approval banner or the review/confirm controls.
  if (pstate && pstate !== "proposed" && pstate !== "none") return false;
  if (phase && phase !== "proposed" && phase !== "none") return false;
  if (a.prep_paid_bond_missing === true) return false;
  const k = autoStateKey(a);
  if (k === "unknown" || k === "prep_paid" || k === "conflict") return false;
  if (a.approval_required === true) return true;
  if (k === "approval") return true;
  return autoPendingAwaitingApproval(a);
}
function autoNum(v) {
  return v == null || v === "" || !isFinite(Number(v)) ? null : Number(v);
}
/* Plan/preview values: a prepare response (full object with the top-level Phase 3 fields) and its
   plan win, then the preview plan, then a queued pending proposal (intent.plan + plan.approval
   terms), then the additive approval evidence object and finally the autostake status fields.
   Tolerates the alternative field names the backend may use. Every Phase 3 field defaults to
   null/false when the backend/fixture does not report it, so legacy previews and statuses render
   exactly as before. */
function autoPlanView(previewPlan, extra) {
  const a = autoStatus();
  const ex = extra && typeof extra === "object" ? extra : {};
  const res = ex.res && typeof ex.res === "object" && !Array.isArray(ex.res) ? ex.res : null;
  const p = previewPlan && typeof previewPlan === "object" ? previewPlan : a.pending && typeof a.pending === "object" ? a.pending : a;
  // Ordered sources; nested .plan and .plan.approval objects are included (a pending intent
  // carries its BondPlan under .plan and the full approval terms under .plan.approval).
  const srcs = [];
  const add = (o) => {
    if (o && typeof o === "object" && !Array.isArray(o) && srcs.indexOf(o) < 0) srcs.push(o);
  };
  const addWithPlan = (o) => {
    add(o);
    if (o && typeof o === "object" && !Array.isArray(o) && o.plan && typeof o.plan === "object" && !Array.isArray(o.plan)) {
      add(o.plan);
      if (o.plan.approval && typeof o.plan.approval === "object" && !Array.isArray(o.plan.approval)) add(o.plan.approval);
    }
  };
  addWithPlan(res);
  addWithPlan(previewPlan);
  addWithPlan(a.pending);
  const ap = a.approval && typeof a.approval === "object" && !Array.isArray(a.approval) ? a.approval : null;
  // The status always carries an `approval` object; the no-pending one has intent_id null, state
  // "none" and zeroed fee fields, so it is only searched when it holds real evidence.
  if (ap && (ap.intent_id != null || (ap.state != null && String(ap.state) !== "" && String(ap.state).toLowerCase() !== "none") || (ap.phase != null && String(ap.phase) !== "" && String(ap.phase).toLowerCase() !== "none") || ap.result_present === true || ap.prep_paid_bond_missing === true)) add(ap);
  add(a);
  const pick = (keys) => {
    for (const o of srcs) {
      for (const k of keys) {
        if (o[k] != null && o[k] !== "") return o[k];
      }
    }
    return null;
  };
  const pickNum = (keys) => autoNum(pick(keys));
  const pickArr = (keys) => {
    for (const o of srcs) {
      for (const k of keys) {
        if (Array.isArray(o[k])) return o[k];
      }
    }
    return null;
  };
  const pickStr = (keys) => {
    const v = pick(keys);
    return v == null ? null : String(v);
  };
  const pickBool = (keys) => {
    for (const o of srcs) {
      for (const k of keys) {
        if (typeof o[k] === "boolean") return o[k];
      }
    }
    return null;
  };
  const bondAtoms = pickNum(["bond_atoms", "bond_amount_atoms", "amount_atoms", "bond"]);
  const feeAtoms = pickNum(["fee_atoms", "estimated_fee_atoms", "fee"]);
  const maxFeeAtoms = pickNum(["max_fee_atoms", "fee_limit_atoms"]);
  const remainingAfterAtoms = pickNum(["remaining_after_atoms", "remaining_atoms", "after_atoms"]);
  const prepRaw = pick(["prep_required", "preparation_required", "needs_preparation", "requires_preparation"]);
  // A prepare plan carries the preparation itself as plan.prep ({input_atoms,to_self_atoms,...}).
  let prepObj = null;
  for (const o of srcs) {
    if (o.prep && typeof o.prep === "object" && !Array.isArray(o.prep)) {
      prepObj = o.prep;
      break;
    }
  }
  const prepRequired = prepRaw === true || prepRaw === "true" || !!prepObj;
  const exDisc = ex.disclosure_text != null ? String(ex.disclosure_text) : "";
  const disclosure = exDisc || String(extra && extra.fee_disclosure === true && previewPlan && previewPlan.disclosure_text ? previewPlan.disclosure_text : (res && res.disclosure_text) || (p && p.disclosure_text) || (a.pending && a.pending.disclosure_text) || a.disclosure_text || "");
  const feeDisclosure = ex.fee_disclosure === true || disclosure !== "";
  // ---- Phase 3 additive plan fields (exact atoms; null when the backend does not report them) ----
  const bondFeeAtoms = pickNum(["bond_fee_atoms"]);
  const sendFeeAtoms = pickNum(["send_fee_atoms"]);
  const prepFeeRaw = pickNum(["prep_fee_atoms", "prep_payment_fee_atoms"]);
  const prepFeeAtoms = prepFeeRaw != null ? prepFeeRaw : prepObj ? autoNum(prepObj.fee_atoms) : null;
  const mergeFeeRaw = pickNum(["merge_fee_atoms"]);
  const mergeFeeAtoms = mergeFeeRaw != null ? mergeFeeRaw : prepObj ? autoNum(prepObj.merge_fee_atoms) : null;
  const totalFeeRaw = pickNum(["total_fee_atoms"]);
  const totalFeeAtoms = totalFeeRaw != null ? totalFeeRaw : feeAtoms;
  const feeLimitRaw = pickNum(["fee_limit_atoms", "max_total_fee_atoms"]);
  const feeLimitAtoms = feeLimitRaw != null ? feeLimitRaw : maxFeeAtoms;
  const maxTotalRaw = pickNum(["max_total_fee_atoms"]);
  const maxTotalFeeAtoms = maxTotalRaw != null ? maxTotalRaw : feeLimitAtoms;
  const prepInputsRaw = pickArr(["prep_inputs"]);
  const prepInputs = prepInputsRaw ? prepInputsRaw.filter((it) => it && typeof it === "object" && !Array.isArray(it)) : null;
  const atomList = (arr) => (Array.isArray(arr) ? arr.map((x) => autoNum(x)).filter((x) => x != null) : null);
  const prepInputAtomsRaw = pickArr(["prep_input_atoms"]);
  const prepInputAtoms = prepInputAtomsRaw ? atomList(prepInputAtomsRaw) : prepObj && Array.isArray(prepObj.input_atoms) ? atomList(prepObj.input_atoms) : null;
  const prepInputCountRaw = pickNum(["prep_input_count"]);
  const prepInputCount = prepInputCountRaw != null ? prepInputCountRaw : prepInputs && prepInputs.length ? prepInputs.length : prepInputAtoms && prepInputAtoms.length ? prepInputAtoms.length : null;
  const prepInputTotalRaw = pickNum(["prep_input_total_atoms"]);
  let prepInputTotalAtoms = prepInputTotalRaw;
  if (prepInputTotalAtoms == null && prepInputs && prepInputs.length) {
    let s = 0;
    let all = true;
    for (const it of prepInputs) {
      const n = autoNum(it.amount_atoms);
      if (n == null) {
        all = false;
        break;
      }
      s += n;
    }
    if (all) prepInputTotalAtoms = s;
  }
  if (prepInputTotalAtoms == null && prepInputAtoms && prepInputAtoms.length) prepInputTotalAtoms = prepInputAtoms.reduce((s, n) => s + n, 0);
  // prep_to_self_atoms (prepare/approval terms) wins; then the plan's own prep.to_self_atoms (so a
  // preview plan is never shadowed by a stale status estimate); then the status estimate.
  const prepToSelfExplicit = pickNum(["prep_to_self_atoms"]);
  const prepToSelfPlan = prepObj ? autoNum(prepObj.to_self_atoms) : null;
  const prepToSelfAtoms = prepToSelfExplicit != null ? prepToSelfExplicit : prepToSelfPlan != null ? prepToSelfPlan : pickNum(["prep_self_payment_atoms"]);
  const prepPaymentFeeRaw = pickNum(["prep_payment_fee_atoms"]);
  const prepPaymentFeeAtoms = prepPaymentFeeRaw != null ? prepPaymentFeeRaw : prepFeeAtoms;
  const prepFeeFloorRaw = pickNum(["prep_fee_floor_atoms"]);
  const prepFeeFloorAtoms = prepFeeFloorRaw != null ? prepFeeFloorRaw : prepObj ? autoNum(prepObj.fee_floor_atoms) : null;
  const prepChangeRaw = pickNum(["prep_change_atoms"]);
  const prepChangeAtoms = prepChangeRaw != null ? prepChangeRaw : prepObj ? autoNum(prepObj.change_atoms) : null;
  const prepDestRaw = pickStr(["prep_destination"]);
  const prepDestination = prepDestRaw != null ? prepDestRaw : prepObj && prepObj.destination != null ? String(prepObj.destination) : null;
  const mergeCountRaw = pickNum(["merge_count"]);
  const mergeCount = mergeCountRaw != null ? mergeCountRaw : prepObj ? autoNum(prepObj.merge_count) : null;
  const mergeInputCount = pickNum(["merge_input_count"]);
  const mergeFeeFloorAtoms = pickNum(["merge_fee_floor_atoms"]);
  const mergeInputTotalRaw = pickNum(["merge_input_total_atoms"]);
  const mergeInputTotalAtoms = mergeInputTotalRaw != null ? mergeInputTotalRaw : prepObj ? autoNum(prepObj.merge_input_total_atoms) : null;
  const feeFloorBaseAtoms = pickNum(["fee_floor_base_atoms"]);
  const feeFloorPerItemAtoms = pickNum(["fee_floor_per_item_atoms"]);
  const notesAfterAtoms = pickArr(["notes_after_atoms", "notes_after"]);
  const runId = pickStr(["run_id"]);
  const planDigest = pickStr(["plan_digest"]);
  const ownerConfirmedFeeRequired = pickBool(["owner_confirmed_fee_required"]);
  const preparationAllowed = pickBool(["preparation_allowed", "allow_preparation_acknowledged"]);
  return {
    bondAtoms, feeAtoms, maxFeeAtoms, remainingAfterAtoms, prepRequired, disclosure, feeDisclosure,
    bondFeeAtoms, sendFeeAtoms, prepFeeAtoms, mergeFeeAtoms, totalFeeAtoms, feeLimitAtoms, maxTotalFeeAtoms,
    prepInputCount, prepInputs, prepInputAtoms, prepInputTotalAtoms, prepToSelfAtoms, prepPaymentFeeAtoms,
    prepFeeFloorAtoms, prepChangeAtoms, prepDestination,
    mergeCount, mergeInputCount, mergeFeeFloorAtoms, mergeInputTotalAtoms,
    feeFloorBaseAtoms, feeFloorPerItemAtoms, notesAfterAtoms, runId, planDigest,
    ownerConfirmedFeeRequired, preparationAllowed,
  };
}
/* Normalised fee view of a plan/preview: Phase 3 fields with legacy fallbacks (bond fee = fee when
   the backend only reports fee_atoms; total fee = fee when total_fee_atoms is absent). */
function autoFeeView(pv) {
  const v = pv && typeof pv === "object" ? pv : {};
  const bondFee = v.bondFeeAtoms != null ? v.bondFeeAtoms : v.feeAtoms;
  const prepFee = v.prepFeeAtoms != null ? v.prepFeeAtoms : v.prepPaymentFeeAtoms != null ? v.prepPaymentFeeAtoms : null;
  const mergeCount = v.mergeCount != null ? v.mergeCount : 0;
  const mergeFee = v.mergeFeeAtoms != null ? v.mergeFeeAtoms : null;
  const mergeShown = Number(mergeCount) > 0 || (mergeFee != null && Number(mergeFee) > 0);
  const totalFee = v.totalFeeAtoms != null ? v.totalFeeAtoms : v.feeAtoms != null ? v.feeAtoms : null;
  const feeLimit = v.feeLimitAtoms != null ? v.feeLimitAtoms : v.maxFeeAtoms != null ? v.maxFeeAtoms : null;
  const maxTotalFee = v.maxTotalFeeAtoms != null ? v.maxTotalFeeAtoms : feeLimit;
  const prepShown = v.prepRequired === true || (prepFee != null && Number(prepFee) > 0);
  const prepFeeShown = prepFee != null ? prepFee : v.prepRequired === true ? 0 : null;
  const overLimit = totalFee != null && feeLimit != null && Number(totalFee) > Number(feeLimit);
  const hasBreakdown = v.bondFeeAtoms != null || (prepFee != null && Number(prepFee) > 0) || (mergeFee != null && Number(mergeFee) > 0) || (v.totalFeeAtoms != null && v.feeAtoms != null && v.totalFeeAtoms !== v.feeAtoms);
  return {
    bondFee, prepFee, prepFeeShown, prepShown, mergeCount, mergeFee, mergeShown, totalFee, feeLimit, maxTotalFee, overLimit, hasBreakdown,
    prepToSelf: v.prepToSelfAtoms != null ? v.prepToSelfAtoms : null,
    prepChange: v.prepChangeAtoms != null ? v.prepChangeAtoms : null,
    prepFloor: v.prepFeeFloorAtoms != null ? v.prepFeeFloorAtoms : null,
    prepDestination: v.prepDestination != null ? String(v.prepDestination) : "",
    mergeFloor: v.mergeFeeFloorAtoms != null ? v.mergeFeeFloorAtoms : null,
    mergeInputTotal: v.mergeInputTotalAtoms != null ? v.mergeInputTotalAtoms : null,
  };
}
/* Inputs count / total / change summary of a same-wallet preparation (null-safe). */
function autoPrepSummary(pv) {
  const v = pv && typeof pv === "object" ? pv : {};
  const inputs = Array.isArray(v.prepInputs) && v.prepInputs.length ? v.prepInputs.filter((it) => it && typeof it === "object" && !Array.isArray(it)) : null;
  const atoms = Array.isArray(v.prepInputAtoms) && v.prepInputAtoms.length ? v.prepInputAtoms.map((x) => autoNum(x)).filter((x) => x != null) : null;
  let count = v.prepInputCount != null ? v.prepInputCount : null;
  if (count == null && inputs && inputs.length) count = inputs.length;
  if (count == null && atoms && atoms.length) count = atoms.length;
  let total = v.prepInputTotalAtoms != null ? v.prepInputTotalAtoms : null;
  if (total == null && inputs && inputs.length) {
    let s = 0;
    let all = true;
    for (const it of inputs) {
      const n = autoNum(it.amount_atoms);
      if (n == null) {
        all = false;
        break;
      }
      s += n;
    }
    if (all) total = s;
  }
  if (total == null && atoms && atoms.length) total = atoms.reduce((s, n) => s + n, 0);
  return { count, total, inputs, atoms };
}
function planReasonText(plan) {
  const s = plan && typeof plan === "object" ? plan : {};
  // Prefer the human message over the short machine reason code.
  const why = s.message || s.reason || s.waiting_reason || s.error || s.next_action || "";
  return why ? String(why) : "";
}
/* Explicit negative plan flags only: a refreshed preview after preview_changed stays confirmable
   (the warning asks the owner to confirm again); an ineligible / not-approvable plan disables it. */
function planIneligibleReason(plan) {
  const s = plan && typeof plan === "object" ? plan : {};
  const st = String(s.status || "").toLowerCase();
  const neg = s.eligible === false || s.ok === false || s.can_approve === false || s.approval_required === false || s.eligible_now === false || st === "not_eligible" || st === "ineligible" || st === "below_threshold" || st === "changed" || st === "failed" || st === "error";
  if (!neg) return "";
  return planReasonText(s) || "Not eligible right now or the inputs changed below the threshold — no bond was created. Review the refreshed status and approve again.";
}
function autoConfirmedCount(a) {
  if (a.confirmed_new_bonds != null && isFinite(Number(a.confirmed_new_bonds))) return Math.max(0, Math.trunc(Number(a.confirmed_new_bonds)));
  return a.history.filter((h) => String((h && (h.state || h.status)) || "").toLowerCase() === "confirmed").length;
}
function autoHistoryHtml(a) {
  const hist = a.history;
  if (!hist.length) return `<div class="note" id="asHistoryEmpty">No automatic bonds yet.</div>`;
  return hist
    .map((h, i) => {
      const e = h && typeof h === "object" ? h : { note: String(h == null ? "" : h) };
      const amt = e.amount_atoms != null ? e.amount_atoms : e.bond_atoms != null ? e.bond_atoms : e.amount;
      const fee = e.fee_atoms != null ? e.fee_atoms : e.fee;
      const stRaw = String(e.state != null ? e.state : e.status != null ? e.status : "").trim();
      const height = e.confirm_height != null ? e.confirm_height : e.confirmed_height != null ? e.confirmed_height : e.confirmation_height != null ? e.confirmation_height : e.height != null ? e.height : null;
      const next = e.next_action || e.next || "";
      const stLab = AUTO_STATE_LABELS[stRaw.toLowerCase()] || (stRaw ? stRaw.replace(/_/g, " ") : "—");
      const amtTxt = amt != null ? fmtAtomsZ0(amt) : "—";
      const feeTxt = fee != null ? fmtAtomsZ0(fee) : "—";
      // Phase 3 additive history fields (absent on legacy entries): bond index/id/reference,
      // total/prep/merge fees and preparing/merge payment ids. Every value is escaped.
      const extra = [];
      if (e.bond_index != null) extra.push("bond #" + esc(fmtN(e.bond_index)));
      if (e.bond_id != null && String(e.bond_id) !== "") extra.push("bond id " + esc(String(e.bond_id)));
      if (e.bond_reference != null) extra.push("reference height " + esc(fmtN(e.bond_reference)));
      const totalFeeN = autoNum(e.total_fee_atoms);
      const feeN = autoNum(fee);
      const prepFeeN = autoNum(e.prep_fee_atoms);
      const mergeFeeN = autoNum(e.merge_fee_atoms);
      if (totalFeeN != null && (feeN == null || totalFeeN !== feeN || (prepFeeN != null && prepFeeN > 0) || (mergeFeeN != null && mergeFeeN > 0))) extra.push("total fee " + esc(fmtAtomsZ0(e.total_fee_atoms)));
      if (prepFeeN != null && prepFeeN > 0) extra.push("preparation fee " + esc(fmtAtomsZ0(e.prep_fee_atoms)));
      if (mergeFeeN != null && mergeFeeN > 0) extra.push("merge fees " + esc(fmtAtomsZ0(e.merge_fee_atoms)));
      const pid = Array.isArray(e.prep_payment_ids) ? e.prep_payment_ids.filter((x) => x != null && String(x) !== "") : [];
      if (pid.length) extra.push("prep payments " + esc(pid.map((x) => String(x)).join(", ")));
      const mid = Array.isArray(e.merge_payment_ids) ? e.merge_payment_ids.filter((x) => x != null && String(x) !== "") : [];
      if (mid.length) extra.push("merge payments " + esc(mid.map((x) => String(x)).join(", ")));
      const noteTxt = e.note != null && String(e.note) !== "" ? String(e.note) : "";
      return `<div class="as-hist-row" data-as-history-index="${i}" data-as-history-state="${esc(stRaw)}">
        <span class="as-hist-ic">${icon("layers", "sm")}</span>
        <div class="as-hist-main">
          <div class="as-hist-t">Bond ${esc(amtTxt)} · fee ${esc(feeTxt)} · state ${esc(stRaw || "—")}${height != null ? " · confirmation height " + esc(fmtN(height)) : ""}</div>
          <div class="note">${esc(stLab)}${next ? " · Next action: " + esc(String(next)) : ""}</div>
          ${extra.length ? `<div class="note as-hist-extra" style="overflow-wrap:anywhere">${extra.join(" · ")}</div>` : ""}
          ${noteTxt ? `<div class="note as-hist-note" style="overflow-wrap:anywhere">${esc(noteTxt)}</div>` : ""}
        </div>
      </div>`;
    })
    .join("");
}
/* Phase 3 recovery view: derive the approval evidence object and the top-level flags from the
   status (tolerant of older backends/fixtures where none of these fields exist). */
function autoUnresolvedInfo(a) {
  a = a || autoStatus();
  const ap = a.approval && typeof a.approval === "object" && !Array.isArray(a.approval) ? a.approval : null;
  const pend = a.pending && typeof a.pending === "object" ? a.pending : null;
  const out = pend && pend.outcome && typeof pend.outcome === "object" ? pend.outcome : null;
  const pstate = String((pend && pend.state) || a.pending_state || "").toLowerCase().trim();
  const phase = String(a.approval_phase || (ap && ap.phase) || "").toLowerCase().trim();
  const apState = String((ap && ap.state) || "").toLowerCase().trim();
  const state = pstate || apState;
  const conflictText = String((ap && ap.conflict) || (pend && pend.conflict) || (out && out.conflict) || (typeof a.conflict === "string" ? a.conflict : "") || "").trim();
  const manualConflict = conflictText !== "" || (ap && String(ap.reason || "").toLowerCase() === "manual_conflict");
  const conflictable = state === "pending" || state === "unknown" || state === "prep_paid" || phase === "pending" || phase === "unknown" || phase === "prep_paid_bond_missing" || String(a.auto_state || "").toLowerCase() === "pending";
  const prepPaid = phase === "prep_paid_bond_missing" || state === "prep_paid" || (ap && ap.prep_paid_bond_missing === true) || a.prep_paid_bond_missing === true;
  const unknown = state === "unknown" || phase === "unknown";
  let key = "";
  if (manualConflict && conflictable) key = "conflict";
  else if (prepPaid) key = "prep_paid";
  else if (unknown) key = "unknown";
  else if (state === "approved" || state === "submitting" || phase === "submitting") key = "submitting";
  else if (state === "broadcast" || phase === "broadcast") key = "broadcast";
  else if (state === "pending" || phase === "pending") key = "pending";
  else if (state === "confirmed" || phase === "confirmed") key = "confirmed";
  else if (state === "failed" || phase === "failed") key = "failed";
  else if (state === "cancelled" || phase === "cancelled") key = "cancelled";
  else if (state === "stopped" || phase === "stopped") key = "stopped";
  const resultPresent = !!((ap && ap.result_present === true) || (out && typeof out.phase === "string" && out.phase !== ""));
  // Only show the recovery block when something is unresolved or a result/evidence exists; a
  // Proposed proposal awaiting approval (or an empty/off status) never shows it.
  const show = key !== "" && !!(
    (state && state !== "none" && state !== "proposed") ||
    (phase && phase !== "none" && phase !== "proposed") ||
    prepPaid || unknown || manualConflict || resultPresent ||
    (ap && (ap.can_reconcile === true || ap.can_dismiss === true))
  );
  const canDismiss = a.can_dismiss === true || (ap && ap.can_dismiss === true);
  const canReconcile = a.can_reconcile === true || (ap && ap.can_reconcile === true) || (ap && Array.isArray(ap.allowed_actions) && ap.allowed_actions.indexOf("reconcile") >= 0);
  const intentId = pend && pend.id != null ? pend.id : ap && ap.intent_id != null ? ap.intent_id : null;
  const dismissReason = String((ap && ap.dismiss_reason) || "").trim() || (!canDismiss ? "verified evidence that no bond was created is missing" : "");
  return {
    show, key, label: AUTO_UNRESOLVED_LABELS[key] || "",
    state, phase, intentId, conflictText, manualConflict, prepPaid, unknown, resultPresent,
    canDismiss, canReconcile, dismissReason,
    busy: S.autoBusy === true,
    showActions: AUTO_UNRESOLVED_ACTION_KEYS.indexOf(key) >= 0 || canReconcile || canDismiss,
    ap, pend, out,
  };
}
/* #asUnresolved recovery block: evidence for an unresolved / in-flight / result-bearing intent,
   with Reconcile (#asReconcileBtn) and Dismiss proposal (#asDismissBtn, disabled unless the
   server reports can_dismiss) actions. Never rendered for a Proposed proposal. Every dynamic
   value is escaped. */
function autoUnresolvedHtml(a) {
  a = a || autoStatus();
  const info = autoUnresolvedInfo(a);
  if (!info.show) return "";
  const ap = info.ap || {};
  const pend = info.pend || {};
  const out = info.out || {};
  const pv = autoPlanView(null, null);
  const rows = [];
  // ---- intent identity ----
  const runId = ap.run_id != null && String(ap.run_id) !== "" ? String(ap.run_id) : pend.run_id != null && String(pend.run_id) !== "" ? String(pend.run_id) : "";
  const digest = ap.plan_digest != null && String(ap.plan_digest) !== "" ? String(ap.plan_digest) : pend.plan && pend.plan.plan_digest ? String(pend.plan.plan_digest) : pend.plan && pend.plan.approval && pend.plan.approval.plan_digest ? String(pend.plan.approval.plan_digest) : "";
  if (info.intentId != null) rows.push(krow("Intent", `<span id="asUnresolvedIntent" class="mono tiny">#${esc(String(info.intentId))}${runId ? " · run " + esc(shortHash(runId, 10)) : ""}${digest ? " · plan " + esc(shortHash(digest, 8)) : ""}</span>`));
  const reasonCode = String(ap.reason || a.reason || "").trim();
  if (reasonCode && reasonCode.toLowerCase() !== info.key) rows.push(krow("Reason", `<span id="asUnresolvedReason" class="mono tiny">${esc(reasonCode)}</span>`));
  // ---- bond ids / index / reference / commitment ----
  const bondObjs = Array.isArray(out.bonds) ? out.bonds.filter((b) => b && typeof b === "object") : [];
  const b0 = bondObjs.length ? bondObjs[0] : null;
  const bondIds = Array.isArray(ap.bond_ids) && ap.bond_ids.length ? ap.bond_ids.map((x) => String(x)).filter((x) => x !== "") : bondObjs.map((b) => (b.id != null ? String(b.id) : "")).filter((x) => x !== "");
  const bondIndex = ap.bond_index != null ? ap.bond_index : b0 && b0.index != null ? b0.index : null;
  const bondRef = ap.bond_reference_height != null ? ap.bond_reference_height : b0 && b0.reference_height != null ? b0.reference_height : null;
  const bondCommit = ap.bond_commitment != null && ap.bond_commitment !== "" ? String(ap.bond_commitment) : b0 && b0.commitment ? String(b0.commitment) : "";
  if (bondIds.length) rows.push(krow("Bond id" + (bondIds.length === 1 ? "" : "s"), `<span id="asUnresolvedBondIds" class="mono tiny">${esc(bondIds.join(", "))}</span>`));
  if (bondIndex != null) rows.push(krow("Bond index", `<span id="asUnresolvedBondIndex">#${esc(String(bondIndex))}</span>`));
  if (bondRef != null) rows.push(krow("Bond reference height", `<span id="asUnresolvedBondRef">${esc(fmtN(bondRef))}</span>`));
  if (bondCommit) rows.push(krow("Bond commitment", `<span id="asUnresolvedBondCommitment" class="mono tiny">${esc(bondCommit)}</span>`));
  if (pend.broadcast_txid != null && String(pend.broadcast_txid) !== "") rows.push(krow("Broadcast txid", `<span class="mono tiny">${esc(String(pend.broadcast_txid))}</span>`));
  if ((b0 && b0.unconfirmed === true) || ap.bond_unconfirmed === true) rows.push(krow("Unconfirmed bond", `<span id="asUnresolvedBondUnconfirmed">The bond creation is unconfirmed (awaiting inclusion or expiry).</span>`));
  // ---- preparing / merge payments ----
  const payHtml = (list, id) => {
    const items = list.map((p, idx) => {
      if (!p || typeof p !== "object") return `<span class="mono tiny">${esc(String(p == null ? "" : p))}</span>`;
      const bits = [];
      if (p.kind != null && String(p.kind) !== "") bits.push(String(p.kind));
      if (p.id != null && String(p.id) !== "") bits.push(String(p.id));
      if (p.amount_atoms != null) bits.push("amount " + fmtAtomsZ0(p.amount_atoms));
      if (p.fee_atoms != null) bits.push("fee " + fmtAtomsZ0(p.fee_atoms));
      if (p.change_atoms != null) bits.push("change " + fmtAtomsZ0(p.change_atoms));
      if (p.reference_height != null) bits.push("ref height " + fmtN(p.reference_height));
      if (p.unconfirmed === true) bits.push("unconfirmed");
      return `<span class="mono tiny" data-as-payment="${idx}">${esc(bits.join(" · "))}</span>`;
    });
    return `<span id="${id}">${items.join("<br>")}</span>`;
  };
  const prepPays = Array.isArray(ap.prep_payments) && ap.prep_payments.length ? ap.prep_payments : Array.isArray(out.prep_payments) ? out.prep_payments : [];
  const mergePays = Array.isArray(ap.merges) && ap.merges.length ? ap.merges : Array.isArray(out.merges) ? out.merges : [];
  const prepIds = prepPays.length ? prepPays.map((p) => (p && p.id != null ? String(p.id) : "")).filter((s) => s !== "") : Array.isArray(ap.prep_payment_ids) ? ap.prep_payment_ids.map((x) => String(x)).filter((s) => s !== "") : [];
  const mergeIds = mergePays.length ? mergePays.map((p) => (p && p.id != null ? String(p.id) : "")).filter((s) => s !== "") : Array.isArray(ap.merge_payment_ids) ? ap.merge_payment_ids.map((x) => String(x)).filter((s) => s !== "") : [];
  if (prepPays.length) rows.push(krow("Preparing payment" + (prepPays.length === 1 ? "" : "s"), payHtml(prepPays, "asUnresolvedPrepPayments")));
  else if (prepIds.length) rows.push(krow("Preparing payment id" + (prepIds.length === 1 ? "" : "s"), `<span id="asUnresolvedPrepPayments" class="mono tiny">${esc(prepIds.join(", "))}</span>`));
  if (mergePays.length) rows.push(krow("Merge payment" + (mergePays.length === 1 ? "" : "s"), payHtml(mergePays, "asUnresolvedMergePayments")));
  else if (mergeIds.length) rows.push(krow("Merge payment id" + (mergeIds.length === 1 ? "" : "s"), `<span id="asUnresolvedMergePayments" class="mono tiny">${esc(mergeIds.join(", "))}</span>`));
  // ---- fees ----
  const prepFee = autoNum(ap.prep_fee_atoms);
  const mergeFee = autoNum(ap.merge_fee_atoms);
  // Fees paid: the recorded outcome, the pending outcome or the result file (the highest known
  // value wins so an early zeroed outcome never hides the fees the result file discloses).
  const feeCandidates = [ap.fees_paid_atoms, out.fees_paid_atoms, ap.result_fees_paid_atoms].map((x) => autoNum(x)).filter((x) => x != null);
  const feesPaid = feeCandidates.length ? Math.max.apply(null, feeCandidates) : null;
  const planTotal = pv.totalFeeAtoms;
  const prepToSelfN = autoNum(ap.prep_to_self_atoms);
  const hasPendingPlan = !!(pend && pend.plan && typeof pend.plan === "object");
  if (prepFee != null && (prepFee > 0 || prepPays.length || prepIds.length)) rows.push(krow("Preparation fees paid", `<span id="asUnresolvedPrepFee">${esc(fmtAtomsZ0(prepFee))}</span>`));
  if (mergeFee != null && (mergeFee > 0 || mergePays.length || mergeIds.length)) rows.push(krow("Merge fees paid", `<span id="asUnresolvedMergeFee">${esc(fmtAtomsZ0(mergeFee))}</span>`));
  if (hasPendingPlan && planTotal != null) rows.push(krow("Total fee (approved plan)", `<span id="asUnresolvedPlanTotalFee">${esc(fmtAtomsZ0(planTotal))}</span>`));
  if (feesPaid != null && (feesPaid > 0 || prepPays.length || mergePays.length || ap.result_fees_paid_atoms != null || out.fees_paid_atoms != null)) rows.push(krow("Fees paid", `<span id="asUnresolvedFeesPaid">${esc(fmtAtomsZ0(feesPaid))}</span>`));
  if (prepToSelfN != null && prepToSelfN > 0) rows.push(krow("Preparation returned to this wallet", `<span id="asUnresolvedPrepToSelf">${esc(fmtAtomsZ0(prepToSelfN))} (same-wallet funds return minus the burned fees)</span>`));
  // ---- stake result recorded for this intent ----
  const resPresent = ap.result_present === true || !!(out && typeof out.phase === "string" && out.phase !== "");
  const resPhase = ap.result_phase != null ? String(ap.result_phase) : out && out.phase != null ? String(out.phase) : "";
  const resError = ap.result_error != null && String(ap.result_error) !== "" ? String(ap.result_error) : out && out.error != null && String(out.error) !== "" ? String(out.error) : "";
  const resSubmitted = typeof ap.result_submitted === "boolean" ? ap.result_submitted : out && typeof out.submitted === "boolean" ? out.submitted : null;
  const resComplete = typeof ap.result_complete === "boolean" ? ap.result_complete : out && typeof out.complete === "boolean" ? out.complete : null;
  const resOk = typeof ap.result_ok === "boolean" ? ap.result_ok : out && typeof out.ok === "boolean" ? out.ok : null;
  if (resPresent) {
    const bits = [];
    if (resPhase) bits.push("phase " + resPhase);
    if (resSubmitted != null) bits.push("submitted " + (resSubmitted ? "yes" : "no"));
    if (resComplete != null) bits.push("complete " + (resComplete ? "yes" : "no"));
    if (resOk != null) bits.push("ok " + (resOk ? "yes" : "no"));
    if (ap.result_present === true && ap.result_valid === false) bits.push("unreadable result");
    rows.push(krow("Stake result", `<span id="asUnresolvedResult">${esc(bits.length ? bits.join(" · ") : "present")}</span>`));
  }
  if (resError) rows.push(krow("Result error", `<span id="asUnresolvedResultError">${esc(resError)}</span>`));
  if (ap.result_present === true && ap.result_valid === true && ap.result_plan_digest_matches === false) rows.push(krow("Plan digest", `<span id="asUnresolvedDigestMismatch">The stake result plan digest does not match the approved plan — review before dismissing.</span>`));
  // ---- creation deadline / node tip / payment window ----
  const deadline = ap.bond_deadline_height != null ? ap.bond_deadline_height : out.bond_deadline_height != null ? out.bond_deadline_height : null;
  const tip = ap.node_tip_height != null ? ap.node_tip_height : null;
  const deadlinePassed = typeof ap.deadline_passed === "boolean" ? ap.deadline_passed : deadline != null && tip != null ? Number(tip) > Number(deadline) : false;
  if (deadline != null) rows.push(krow("Bond creation deadline", `<span id="asUnresolvedDeadline">height ${esc(fmtN(deadline))} · ${deadlinePassed ? "passed (node tip is past the deadline)" : "not passed yet"}</span>`));
  if (tip != null) rows.push(krow("Node tip height", `<span id="asUnresolvedNodeTip">${esc(fmtN(tip))}</span>`));
  if (ap.node_payment_window != null) rows.push(krow("Payment window", `<span id="asUnresolvedPaymentWindow">${esc(fmtN(ap.node_payment_window))} blocks</span>`));
  // ---- cached bonds list / baseline ----
  if (ap.cache_fresh != null || ap.baseline_known != null || Array.isArray(ap.cache_idx_100) || Array.isArray(ap.new_bond_indices)) {
    const cbits = [];
    cbits.push(ap.cache_fresh === true ? "fresh (scanned after approval" + (ap.cache_at != null ? " at " + fmtDateTime(ap.cache_at) : "") + ")" : "missing or older than the approval");
    cbits.push(ap.baseline_known === true ? "baseline 100 Z0 bond indices [" + (Array.isArray(ap.baseline_idx) ? ap.baseline_idx.join(", ") : "") + "]" : "baseline unknown");
    if (Array.isArray(ap.cache_idx_100)) cbits.push("cached 100 Z0 indices [" + ap.cache_idx_100.join(", ") + "]");
    if (Array.isArray(ap.new_bond_indices)) cbits.push("new indices " + (ap.new_bond_indices.length ? "[" + ap.new_bond_indices.join(", ") + "]" : "none"));
    rows.push(krow("Cached bonds list", `<span id="asUnresolvedCache">${esc(cbits.join(" · "))}</span>`));
  }
  // ---- conflict text ----
  if (info.conflictText) rows.push(krow("Conflict", `<span id="asUnresolvedConflict">${esc(info.conflictText)}</span>`));
  else if (info.manualConflict) rows.push(krow("Conflict", `<span id="asUnresolvedConflict">Manual conflict flagged — review the bond list before any dismissal.</span>`));
  // ---- actions ----
  const actionsHtml = info.showActions
    ? `<div class="rowf mt12">
        <button type="button" class="btn btn-soft btn-sm" id="asReconcileBtn" onclick="reconcileAutoStake()" ${info.busy ? "disabled" : ""}>${icon("refresh")}Reconcile</button>
        <button type="button" class="btn btn-danger btn-sm" id="asDismissBtn" onclick="dismissAutoStake()" ${info.canDismiss && !info.busy ? "" : "disabled"}>${icon("x")}Dismiss proposal</button>
      </div>
      ${!info.canDismiss ? `<div class="note mt8" id="asDismissReason">Dismiss disabled: ${esc(info.dismissReason || "verified evidence that no bond was created is missing")}</div>` : ""}
      <div class="note mt8">Reconcile only checks the cached bonds list and the wallet state — it never broadcasts and never creates a replacement bond. Dismiss is offered only with verified evidence that no bond was created: preparing/merge payment funds return to this wallet minus the burned fees, and a bond that appears later is surfaced as a late bond (never counted twice).</div>`
    : "";
  const tone = info.key === "confirmed" ? "ok" : info.key === "failed" ? "bad" : info.key === "unknown" || info.key === "prep_paid" || info.key === "conflict" ? "warn" : "blue";
  return `<div class="as-pending" id="asUnresolved" data-as-unresolved-state="${esc(info.key)}" role="status">
    <div class="rowf"><span class="chip ${tone}" id="asUnresolvedState">${icon("alert", "sm")}${esc(info.label || info.key)}</span><span class="sp"></span>${info.intentId != null ? `<b class="tiny">Intent #${esc(String(info.intentId))}</b>` : ""}</div>
    ${rows.length ? `<div class="rows tight mt8">${rows.join("")}</div>` : ""}
    ${actionsHtml}
  </div>`;
}
/* Staking view card #asCard: auto switch reflection, state label, reason, next action, confirmed
   count, fee info, unresolved recovery block (#asUnresolved), pending proposal block, review
   button and history. Phase 3 fee/plan rows are additive: without the new fields the card is
   byte-for-byte the previous layout. */
function autoStakeCardHtml() {
  const a = autoStatus();
  const k = autoStateKey(a);
  const label = AUTO_STATE_LABELS[k] || "Off";
  const autoOn = a.auto === true;
  const needs = autoNeedsApproval(a);
  const pending = a.pending && typeof a.pending === "object" ? a.pending : null;
  const pv = autoPlanView(null, null);
  const fv = autoFeeView(pv);
  const ps = autoPrepSummary(pv);
  const bondAtoms = pv.bondAtoms != null ? pv.bondAtoms : 10000000000;
  const thresholdAtoms = a.threshold_atoms != null && isFinite(Number(a.threshold_atoms)) ? Number(a.threshold_atoms) : 11000000000;
  const conf = autoConfirmedCount(a);
  const reason = String(a.message || a.reason || "").trim() || "—";
  const next = String(a.next_action || "").trim() || "—";
  let feeInfo = "Fee: " + fmtAtomsZ0(pv.feeAtoms) + " · Fee limit: " + fmtAtomsZ0(pv.maxFeeAtoms) + " · Bond size: " + fmtAtomsZ0(bondAtoms) + " · Trigger threshold: " + fmtAtomsZ0(thresholdAtoms);
  // Phase 3 additive fee breakdown (only when the backend reports the new plan fields).
  if (fv.hasBreakdown) {
    feeInfo += " · Bond fee: " + fmtAtomsZ0(fv.bondFee);
    if (fv.prepShown) feeInfo += " · Preparation fee: " + fmtAtomsZ0(fv.prepFeeShown != null ? fv.prepFeeShown : 0) + (fv.prepFloor != null && fv.prepFloor > 0 ? " (chain fee floor " + fmtAtomsZ0(fv.prepFloor) + ")" : "");
    if (fv.mergeShown) feeInfo += " · Merge fees: " + fmtAtomsZ0(fv.mergeFee != null ? fv.mergeFee : 0);
    feeInfo += " · Total fee: " + fmtAtomsZ0(fv.totalFee);
  }
  const extraRows = [];
  if (pending || needs) {
    if (pv.bondFeeAtoms != null) extraRows.push(krow("Bond fee", `<span id="asPendingBondFee">${esc(fmtAtomsZ0(pv.bondFeeAtoms))}</span>`));
    if (pv.prepFeeAtoms != null && (pv.prepRequired || pv.prepFeeAtoms > 0)) extraRows.push(krow("Preparation fee", `<span id="asPendingPrepFee">${esc(fmtAtomsZ0(pv.prepFeeAtoms))}</span>` + (pv.prepFeeFloorAtoms != null && pv.prepFeeFloorAtoms > 0 ? " (includes chain fee floor " + esc(fmtAtomsZ0(pv.prepFeeFloorAtoms)) + ")" : "")));
    if (fv.mergeShown) extraRows.push(krow("Merge fees", `<span id="asPendingMergeFee">${esc(fmtAtomsZ0(pv.mergeFeeAtoms != null ? pv.mergeFeeAtoms : 0))}</span>` + (pv.mergeCount != null && pv.mergeCount > 0 ? " (" + esc(String(pv.mergeCount)) + " merge" + (Number(pv.mergeCount) === 1 ? "" : "s") + (pv.mergeInputTotalAtoms != null ? ", inputs " + esc(fmtAtomsZ0(pv.mergeInputTotalAtoms)) : "") + ")" : "")));
    if (pv.totalFeeAtoms != null && pv.feeAtoms != null && pv.totalFeeAtoms !== pv.feeAtoms) extraRows.push(krow("TOTAL fee", `<b id="asPendingTotalFee">${esc(fmtAtomsZ0(pv.totalFeeAtoms))}</b>`));
    if (pv.prepRequired) {
      if (ps.count != null) extraRows.push(krow("Preparing inputs", `<span id="asPendingPrepInputs">${esc(String(ps.count) + " input note" + (Number(ps.count) === 1 ? "" : "s") + (ps.total != null ? " totalling " + fmtAtomsZ0(ps.total) : ""))}</span>`));
      if (pv.prepToSelfAtoms != null) extraRows.push(krow("To-self payment", `<span id="asPendingPrepToSelf">${esc(fmtAtomsZ0(pv.prepToSelfAtoms))} to this wallet only</span>`));
      if (pv.prepChangeAtoms != null) extraRows.push(krow("Preparation change", `<span id="asPendingPrepChange">${esc(fmtAtomsZ0(pv.prepChangeAtoms))}</span>`));
    }
  }
  const overNote = (pending || needs) && fv.overLimit ? `<div class="banner warn mt8" id="asPendingFeeOver" role="status">${icon("alert")}<div class="bn-body">The total fee of <b>${esc(fmtAtomsZ0(fv.totalFee))}</b> exceeds the fee limit of <b>${esc(fmtAtomsZ0(fv.feeLimit))}</b>. A validated Phase 3 plan above the fee limit is refused by the backend — raise the fee limit in Settings → Staking automation and prepare again.</div></div>` : "";
  const pendingHtml = pending || needs
    ? `<div class="as-pending" id="asPending">
        <div class="don-label">Pending bond proposal</div>
        <div class="rows tight">
          ${krow("Bond amount", esc(fmtAtomsZ0(bondAtoms)))}
          ${krow("Owner", "This wallet")}
          ${krow("Fee", esc(fmtAtomsZ0(pv.feeAtoms)))}
          ${krow("Total fee limit", esc(fmtAtomsZ0(pv.maxFeeAtoms)))}
          ${krow("Remaining spendable after", esc(fmtAtomsZ0(pv.remainingAfterAtoms)))}
          ${krow("Preparation", pv.prepRequired ? "Same-wallet preparation required (moves " + esc(fmtAtomsZ0(bondAtoms)) + " into one note for this wallet only — no external payment)" : "Not required")}${extraRows.length ? "\n          " + extraRows.join("") : ""}
        </div>${overNote ? "\n        " + overNote : ""}
        ${pv.disclosure ? `<div class="note mt8">${esc(pv.disclosure)}</div>` : ""}
        <div class="note mt8">Nothing is signed while spending is locked. A fresh authentication is required for each bond.</div>
      </div>`
    : "";
  const unresolvedHtml = autoUnresolvedHtml(a);
  return `<div class="card mt16" id="asCard">
    <div class="card-h"><div class="card-ic">${icon("layers")}</div><h2>Automatic Staking</h2><span class="sp"></span><span class="chip ${autoStateTone(k)}" id="asState">${esc(label)}</span><span class="as-lock" id="spendLockState">${esc(spendLockStateText())}</span><span class="hero-eye-text" id="eyeStateText" role="status">${esc(eyeStateTextNow())}</span></div>
    <div class="lrow wrap">
      <div class="lr-ic neutral">${icon("layers")}</div>
      <div class="lr-main">
        <div class="lr-t">Automatic staking — ${esc(fmtAtomsZ0(bondAtoms))} bond at ${esc(fmtAtomsZ0(thresholdAtoms))} confirmed spendable</div>
        <div class="lr-s">While spending is locked a proposal is queued and you approve it with fresh authentication; nothing is signed while locked.</div>
      </div>
      <div class="lr-right"><span class="switch as-ro ${autoOn ? "on" : ""}" id="asAutoSwitch" role="switch" aria-checked="${autoOn}" aria-readonly="true" aria-label="Automatic staking ${autoOn ? "on" : "off"}" title="Automatic staking is ${autoOn ? "on" : "off"} — change it in Settings → Staking automation"></span></div>
    </div>
    <div class="rows tight mt12">
      ${krow("Reason", `<span id="asReason">${esc(reason)}</span>`)}
      ${krow("Next action", `<span id="asNext">${esc(next)}</span>`)}
      ${krow("Confirmed", `<span id="asConfirmedCount">Confirmed new bonds: ${esc(String(conf))}</span>`)}
      ${krow("Fees", `<span id="asFeeInfo">${esc(feeInfo)}</span>`)}
    </div>
    ${needs ? `<div class="banner warn mt12" id="asApprovalBanner">${icon("alert")}<div class="bn-body"><b>Approval required</b> — a bond proposal is waiting. Nothing is signed while spending is locked; approve it with fresh authentication. <button type="button" class="btn btn-primary btn-sm" id="asReviewBtn" onclick="openAutoStakeModal()">${icon("layers")}Review bond proposal</button></div></div>` : ""}
    ${unresolvedHtml ? unresolvedHtml + "\n    " : ""}${pendingHtml}
    <div class="mt12"><div class="don-label">Automatic bond history</div><div id="asHistory" class="as-hist">${autoHistoryHtml(a)}</div></div>
    <div class="note mt8">Background signing is not available: while spending is locked every bond needs your approval with fresh authentication. Disabling automatic staking stops new signatures immediately. The wallet relocks after each bond. Fails closed on restore, recovery or identity change; never makes ordinary sends.</div>
  </div>`;
}
/* Settings → Staking automation card #autoStakeCard. */
function autoStakeSettingsCardHtml() {
  const a = autoStatus();
  const k = autoStateKey(a);
  const autoOn = a.auto === true;
  const needs = autoNeedsApproval(a);
  const termRaw = String(a.term || (autoOn || a.term_approved === true ? "open" : "")).trim();
  const termApproved = a.term_approved !== false && !!termRaw;
  const termLabel = termRaw === "open" || termRaw === "" ? "Open-ended" : termRaw;
  const termTxt = termApproved ? "Approved term: " + termLabel + " (" + (termRaw || "open") + ")" : "Approved term: not approved";
  const idRaw = a.identity || a.wallet_binding || a.owner_identity || a.binding || a.wallet_fingerprint || a.identity_fingerprint || a.owner_fingerprint || "";
  const idTxt = typeof idRaw === "string" ? idRaw : idRaw && typeof idRaw === "object" ? String(idRaw.fingerprint || idRaw.id || idRaw.hash || idRaw.binding || "") : "";
  const idShort = idTxt ? (idTxt.length > 22 ? idTxt.slice(0, 10) + "…" + idTxt.slice(-8) : idTxt) : a.identity_bound === true ? "bound (fingerprint not reported)" : a.identity_bound === false ? "not bound" : "—";
  const feeNow = a.max_fee_atoms != null && isFinite(Number(a.max_fee_atoms)) ? Number(a.max_fee_atoms) : 0;
  const feeVal = formOr("as.fee", atomsDecimalText(feeNow) || "0");
  const bgPerm = "Background signing: not available — every bond needs your approval while spending is locked";
  const needTxt = String(a.message || a.reason || "").trim() || "a 100 Z0 bond proposal is waiting for your approval.";
  return `<div class="card mt16" id="autoStakeCard">
    <div class="card-h"><div class="card-ic">${icon("layers")}</div><h2>Automatic Staking</h2><span class="sp"></span><span class="chip ${autoStateTone(k)}" id="asSettingsState">${esc(AUTO_STATE_LABELS[k] || "Off")}</span></div>
    <div class="note">When enabled, automatic staking proposes one 100 Z0 bond owned by this wallet whenever confirmed spendable funds reach 110 Z0. Off by default.</div>
    ${needs ? `<div class="banner warn mt12" id="asApprovalNeeded" role="status">${icon("alert")}<div class="bn-body"><b>Approval required</b> — ${esc(needTxt)} <button type="button" class="btn btn-primary btn-sm" id="asReviewBtnSettings" onclick="openAutoStakeModal()">${icon("layers")}Review bond proposal</button></div></div>` : ""}
    <div class="lrow wrap mt8">
      <div class="lr-ic neutral">${icon("layers")}</div>
      <div class="lr-main"><div class="lr-t">Automatic staking</div><div class="lr-s">100 Z0 bond at 110 Z0 confirmed spendable · fees capped · fresh authentication each time</div></div>
      <div class="lr-right"><button type="button" class="switch ${autoOn ? "on" : ""}" id="setAutoStake" role="switch" aria-checked="${autoOn}" aria-label="Automatic staking" onclick="toggleAutoStake()"></button></div>
    </div>
    <div class="rows tight mt12">
      ${krow("Term", `<span id="asTerm">${esc(termTxt)}</span>`)}
      ${krow("Fee limit (Z0)", `<div class="rowf as-inline"><input id="asFeeLimit" class="input as-num" inputmode="decimal" aria-label="Fee limit in Z0" value="${esc(feeVal)}" oninput="S.forms['as.fee']=this.value"><button type="button" class="btn btn-soft btn-sm" id="asFeeSave" onclick="saveAutoFee()">${icon("check")}Save fee limit</button></div>`)}
    </div>
    <div class="note mt8" id="asBgPerm">${esc(bgPerm)}</div>
    <div class="rows tight mt8">
      ${krow("Approved wallet binding", `<span class="mono tiny" id="asIdentity" title="${esc(idTxt || "no wallet binding reported")}">${esc(idShort)}</span>`)}
    </div>
    <div class="rowf mt12"><button type="button" class="btn btn-ghost" id="asRevoke" onclick="revokeAutoStake()" ${autoOn || a.authorised === true ? "" : "disabled"}>${icon("x")}Revoke automatic staking</button></div>
    <div class="note mt8" id="asHelp">Automatic staking never signs while spending is locked: it queues a proposal and you approve it with fresh authentication. Every bond is exactly 100 Z0 owned by this wallet; confirmed spendable funds of 110 Z0 or more trigger one proposal at a time. Fees are capped at the fee limit you set, and a fee above the limit or a remainder below 10 Z0 is shown for your explicit approval. Disabling stops new signatures immediately. Automatic staking fails closed on restore, recovery or identity change, and it never makes ordinary sends.</div>
  </div>`;
}
function autoModalState() {
  if (!S.autoModal || typeof S.autoModal !== "object") {
    S.autoModal = { preview: null, previewRes: null, intentId: null, previewChanged: false, disclosureText: "", feeDisclosure: false, approvalRequired: false, error: "", loading: false, changed: false, runId: "", planDigest: "", totalFeeAtoms: null, prepRequired: false };
  }
  return S.autoModal;
}
/* Bond approval modal #asApprovalModal (opened from Staking #asReviewBtn and Settings
   #asReviewBtnSettings). Nothing is signed while spending is locked: fresh authentication
   refreshes the preview (POST /api/autostake/approve/prepare) and the owner must then press
   Confirm & create bond (confirm dialog, then POST /api/autostake/approve/commit). Phase 3 adds
   the accurate same-wallet preparation fee preview (bond fee, preparation fee incl. chain fee
   floor, merge fees, TOTAL fee, fee limit, remaining after, inputs/to-self/change), and hides
   Confirm whenever the status reports an unresolved/in-flight intent (never for Proposed). */
function renderAutoStakeModal() {
  const m = autoModalState();
  const pv = autoPlanView(m.preview, { res: m.previewRes, disclosure_text: m.disclosureText, fee_disclosure: m.feeDisclosure });
  const fv = autoFeeView(pv);
  const ps = autoPrepSummary(pv);
  const bondAtoms = pv.bondAtoms != null ? pv.bondAtoms : 10000000000;
  const hasPreview = !!m.preview;
  const ineligibleReason = hasPreview ? planIneligibleReason(m.preview) : "";
  const stNow = autoStatus();
  const unresNow = autoUnresolvedInfo(stNow);
  const unresolvedNow = unresNow.show && !autoPendingAwaitingApproval(stNow);
  const stWhy = String(stNow.message || stNow.reason || "").trim();
  const notApprovalReason = hasPreview && m.approvalRequired !== true ? planReasonText(m.preview) || stWhy || "No bond approval is required right now." : "";
  const unresReason = hasPreview && m.approvalRequired === true && unresolvedNow ? "This bond intent is unresolved (" + (unresNow.label || unresNow.key) + ") — it cannot be approved again. Reconcile or dismiss it from the Staking card." : "";
  const reasonText = ineligibleReason || notApprovalReason || unresReason;
  const confirmShown = hasPreview && m.approvalRequired === true && !unresolvedNow;
  const confirmDisabled = !confirmShown || !!ineligibleReason || m.loading === true;
  const changedWarn = m.previewChanged || m.changed ? `<div class="banner warn mt8" id="asPreviewChanged" role="status">${icon("alert")}<div class="bn-body">Inputs or fees changed — review the refreshed preview and confirm again</div></div>` : "";
  const errHtml = m.error ? `<div class="banner bad mt8" id="asModalErr" role="alert">${icon("alert")}<div class="bn-body">${esc(m.error)}</div></div>` : "";
  const reasonHtml = reasonText ? `<div class="banner warn mt8" id="asPlanReason" role="status">${icon("info")}<div class="bn-body">${esc(reasonText)}</div></div>` : "";
  // Phase 3 fee rows (additive): bond fee (#asPlanFee kept), prep fee, merge fees, TOTAL fee.
  const prepFeeRows = [];
  if (fv.prepShown) prepFeeRows.push(krow("Preparation fee" + (fv.prepFloor != null && Number(fv.prepFloor) > 0 ? " (incl. chain fee floor " + esc(fmtAtomsZ0(fv.prepFloor)) + ")" : ""), `<span id="asPlanPrepFee">${esc(fmtAtomsZ0(fv.prepFeeShown != null ? fv.prepFeeShown : 0))}</span>`));
  if (fv.mergeShown) prepFeeRows.push(krow("Merge fees" + (Number(fv.mergeCount) > 0 ? " (" + esc(String(fv.mergeCount)) + " merge" + (Number(fv.mergeCount) === 1 ? "" : "s") + (fv.mergeInputTotal != null ? ", inputs " + esc(fmtAtomsZ0(fv.mergeInputTotal)) : "") + (fv.mergeFloor != null && Number(fv.mergeFloor) > 0 ? ", chain fee floor " + esc(fmtAtomsZ0(fv.mergeFloor)) : "") + ")" : ""), `<span id="asPlanMergeFee">${esc(fmtAtomsZ0(fv.mergeFee != null ? fv.mergeFee : 0))}</span>`));
  const overBanner = fv.overLimit ? `<div class="banner warn mt8" id="asPlanFeeExceeded" role="status">${icon("alert")}<div class="bn-body"><b>Total fee exceeds the fee limit.</b> The total fee of ${esc(fmtAtomsZ0(fv.totalFee))} is above the fee limit of ${esc(fmtAtomsZ0(fv.feeLimit))}. A validated Phase 3 plan above the fee limit is refused by the backend — raise the fee limit in Settings → Staking automation and prepare again. An older disclosure-only engine requires explicit confirmation of the disclosed fee.</div></div>` : "";
  const prepDetailRows = [];
  let prepInputsLine = "";
  if (pv.prepRequired) {
    if (ps.count != null) prepDetailRows.push(krow("Preparing inputs", `<span id="asPlanPrepCount">${esc(String(ps.count) + " input note" + (Number(ps.count) === 1 ? "" : "s"))}${ps.total != null ? " totalling " + esc(fmtAtomsZ0(ps.total)) : ""}</span>`));
    if (pv.prepToSelfAtoms != null) prepDetailRows.push(krow("To-self payment", `<span id="asPlanPrepToSelf">${esc(fmtAtomsZ0(pv.prepToSelfAtoms))} to this wallet only</span>`));
    if (pv.prepChangeAtoms != null) prepDetailRows.push(krow("Change returned to this wallet", `<span id="asPlanPrepChange">${esc(fmtAtomsZ0(pv.prepChangeAtoms))}</span>`));
    if (pv.prepFeeFloorAtoms != null) prepDetailRows.push(krow("Chain fee floor (preparation)", `<span id="asPlanPrepFloor">${esc(fmtAtomsZ0(pv.prepFeeFloorAtoms))} (included in the preparation fee)</span>`));
    prepDetailRows.push(krow("Destination", `<span id="asPlanPrepDest">${esc(String(pv.prepDestination || "same_wallet_only") === "same_wallet_only" ? "This wallet only — no external payment" : String(pv.prepDestination))}</span>`));
    const ins = ps.inputs;
    const atoms = ps.atoms;
    if (ins && ins.length) {
      const parts = ins.map((it) => {
        const amtTxt = it.amount_atoms != null ? fmtAtomsZ0(it.amount_atoms) : "—";
        const hTxt = it.height != null ? " at height " + fmtN(it.height) : "";
        const cTxt = it.commitment != null && String(it.commitment) !== "" ? " (" + shortHash(String(it.commitment), 8) + ")" : "";
        return esc(amtTxt + hTxt + cTxt);
      });
      prepInputsLine = `<div class="note mt8" id="asPlanPrepInputs">Input notes: ${parts.join(", ")}</div>`;
    } else if (atoms && atoms.length) {
      prepInputsLine = `<div class="note mt8" id="asPlanPrepInputs">Input notes: ${esc(atoms.map((x) => fmtAtomsZ0(x)).join(", "))}</div>`;
    }
  }
  const prepBanner = pv.prepRequired ? `<div class="banner info mt8" id="asPlanPrep">${icon("info")}<div class="bn-body">Same-wallet preparation: moves ${esc(fmtAtomsZ0(bondAtoms))} into one note for this wallet only — no external payment.${prepDetailRows.length ? `<div class="rows tight mt8">${prepDetailRows.join("")}</div>` : ""}${prepInputsLine}</div></div>` : "";
  const mergeNote = fv.mergeShown ? `<div class="note mt8" id="asPlanMergeNote">Consolidation: ${esc(String(fv.mergeCount || 0))} merge payment${Number(fv.mergeCount) === 1 ? "" : "s"}${fv.mergeInputTotal != null ? ", total inputs " + esc(fmtAtomsZ0(fv.mergeInputTotal)) : ""}${fv.mergeFloor != null && Number(fv.mergeFloor) > 0 ? ", chain fee floor " + esc(fmtAtomsZ0(fv.mergeFloor)) : ""}.</div>` : "";
  const html = `<div id="asApprovalModal">
    ${modalHead("Approve automatic bond proposal", "layers", "One automatic bond of exactly " + esc(fmtAtomsZ0(bondAtoms)) + " owned by this wallet. Nothing is signed while spending is locked.")}
    <div class="modal-body">
      <div class="rows tight">
        ${krow("Bond amount", `<b id="asPlanBond">${esc(fmtAtomsZ0(bondAtoms))}</b>`)}
        ${krow("Owner", `<span id="asPlanOwner">This wallet</span>`)}
        ${krow("Bond fee", `<span id="asPlanFee">${esc(fmtAtomsZ0(fv.bondFee))}</span>`)}
        ${prepFeeRows.join("")}
        ${krow("TOTAL fee", `<b id="asPlanTotalFee" style="font-size:14.5px;font-weight:750">${esc(fmtAtomsZ0(fv.totalFee))}</b>`)}
        ${krow("Fee limit", `<span id="asPlanFeeLimit">${esc(fmtAtomsZ0(fv.feeLimit))}</span>`)}
        ${krow("Total fee limit", `<span id="asPlanMaxFee">${esc(fmtAtomsZ0(pv.maxFeeAtoms))}</span>`)}
        ${krow("Remaining spendable after", `<span id="asPlanRemaining">${esc(fmtAtomsZ0(pv.remainingAfterAtoms))}</span>`)}
      </div>
      ${overBanner}
      ${prepBanner}
      ${mergeNote}
      ${pv.disclosure ? `<div class="banner warn mt8" id="asPlanDisclosure" role="status">${icon("alert")}<div class="bn-body">${esc(pv.disclosure)}</div></div>` : ""}
      ${changedWarn}
      ${reasonHtml}
      ${errHtml}
      <div class="note mt8" id="asLockNote">${icon("lock", "sm")} Nothing is signed while spending is locked. A fresh authentication is required for each bond.</div>
      ${m.loading ? `<div class="loading mt8" id="asModalBusy"><span class="spinner"></span>${hasPreview ? "Confirming…" : "Refreshing the bond preview…"}</div>` : ""}
      ${!hasPreview && !m.loading ? `<div class="note mt8" id="asPreviewHint">Press Approve with fresh authentication to refresh the exact plan, fee and remaining balance. The confirmation button appears after the backend refreshes the preview.</div>` : ""}
    </div>
    <div class="modal-foot">
      <button type="button" class="btn btn-ghost" onclick="closeOverlay()">Close</button>
      <span class="sp"></span>
      <button type="button" class="btn btn-soft" id="asApproveBtn" onclick="asApprovePrepare()" ${m.loading ? "disabled" : ""}>${icon("shield-plain")}Approve with fresh authentication</button>
      ${confirmShown ? `<button type="button" class="btn btn-primary" id="asConfirmBondBtn" onclick="asConfirmBondCommit()" ${confirmDisabled ? "disabled" : ""}>${icon("check")}Confirm &amp; create bond</button>` : ""}
    </div>
  </div>`;
  openOverlay(html, "wide");
  overlayOnClose = null;
}
function openAutoStakeModal() {
  S.autoModal = { preview: null, previewRes: null, intentId: null, previewChanged: false, disclosureText: "", feeDisclosure: false, approvalRequired: false, error: "", loading: false, changed: false, runId: "", planDigest: "", totalFeeAtoms: null, prepRequired: false };
  const mine = S.autoModal;
  renderAutoStakeModal();
  // Quietly refresh the status so the plan shown before approval is current; never clobber an
  // approval that started meanwhile (loading) or a preview that already arrived.
  refreshAuxStatus()
    .then(() => {
      if (S.autoModal === mine && !mine.preview && !mine.loading && overlayKind === "dialog" && overlayOpen()) renderAutoStakeModal();
    })
    .catch(() => {});
}
/* ---- Approval flow: fresh auth -> prepare -> owner confirms -> commit; never signs while locked ---- */
async function asApprovePrepare() {
  const m = autoModalState();
  if (m.loading) return;
  m.error = "";
  m.changed = false;
  m.loading = true;
  renderAutoStakeModal();
  const ok = await reauth("Approve the automatic bond proposal: confirm your wallet passphrase to refresh the exact plan and fee.");
  if (!ok) {
    m.loading = false;
    renderAutoStakeModal();
    return;
  }
  await asPrepareRequest(true);
}
async function asPrepareRequest(mayReauth) {
  const m = autoModalState();
  m.loading = true;
  m.error = "";
  renderAutoStakeModal();
  let res = null;
  try {
    // allow_preparation is an informational acknowledgement only: the server plans a same-wallet
    // preparation from the validated plan when one is required. Fees, caps and paths are never sent.
    res = await postJ("/api/autostake/approve/prepare", { allow_preparation: true });
  } catch (e) {
    const msg = String((e && e.message) || "");
    if (/reauth required/i.test(msg) && mayReauth) {
      const ok = await reauth("Confirm your wallet passphrase again to refresh the automatic bond preview.");
      if (!ok) {
        m.loading = false;
        renderAutoStakeModal();
        return;
      }
      return await asPrepareRequest(false);
    }
    m.loading = false;
    m.preview = null;
    m.previewRes = null;
    m.approvalRequired = false;
    m.runId = "";
    m.planDigest = "";
    m.totalFeeAtoms = null;
    m.error = (e && e.code === "http_404") || /Unexpected response|\(404\)|not found/i.test(msg) ? "Not available in this preview" : msg || "Could not prepare the bond preview";
    renderAutoStakeModal();
    return;
  }
  m.loading = false;
  const plan = res && res.plan && typeof res.plan === "object" ? res.plan : res && res.preview && typeof res.preview === "object" ? res.preview : null;
  if (!plan) {
    m.preview = null;
    m.previewRes = null;
    m.approvalRequired = false;
    m.error = "The bond preview response did not include a plan.";
    renderAutoStakeModal();
    return;
  }
  m.preview = plan;
  m.previewRes = res && typeof res === "object" && !Array.isArray(res) ? res : null;
  m.intentId = res && res.intent_id != null ? res.intent_id : null;
  m.previewChanged = !!(res && res.preview_changed === true);
  m.changed = false;
  const disc = res && res.disclosure_text != null ? String(res.disclosure_text) : "";
  const planDisc = plan && plan.disclosure_text != null ? String(plan.disclosure_text) : "";
  m.disclosureText = disc || planDisc || m.disclosureText || "";
  m.feeDisclosure = !!(res && res.fee_disclosure === true) || m.disclosureText !== "";
  const hasAR = !!(res && Object.prototype.hasOwnProperty.call(res, "approval_required") && res.approval_required != null);
  m.approvalRequired = hasAR ? res.approval_required === true : !planIneligibleReason(plan);
  // Phase 3: keep run_id, plan digest and total fee for the commit payload and confirm dialog
  // (additive; empty/null when an older backend does not report them).
  const pv = autoPlanView(plan, { res: m.previewRes, disclosure_text: m.disclosureText, fee_disclosure: m.feeDisclosure });
  m.runId = (res && res.run_id != null ? String(res.run_id) : "") || (pv.runId != null ? String(pv.runId) : "");
  m.planDigest = pv.planDigest != null ? String(pv.planDigest) : "";
  m.totalFeeAtoms = pv.totalFeeAtoms != null ? pv.totalFeeAtoms : null;
  m.prepRequired = pv.prepRequired === true;
  m.error = "";
  // Refresh the status first so a not-approvable preview can show the backend's refreshed reason.
  try {
    await refreshAuxStatus();
  } catch (e) {}
  renderAutoStakeModal();
}
async function asConfirmBondCommit() {
  const m = autoModalState();
  if (m.loading || !m.preview || m.approvalRequired !== true || planIneligibleReason(m.preview)) return;
  // Never confirm an unresolved / in-flight intent (only a Proposed proposal can be confirmed).
  const stNow = autoStatus();
  if (autoUnresolvedInfo(stNow).show && !autoPendingAwaitingApproval(stNow)) {
    renderAutoStakeModal();
    return;
  }
  const pv = autoPlanView(m.preview, { res: m.previewRes, disclosure_text: m.disclosureText, fee_disclosure: m.feeDisclosure });
  const fv = autoFeeView(pv);
  const ps = autoPrepSummary(pv);
  const bondAtoms = pv.bondAtoms != null ? pv.bondAtoms : 10000000000;
  // Confirmation dialog: the full fee disclosure the owner confirms (bond fee, preparation fee
  // incl. chain floor, merge fees, TOTAL fee, fee limit, max total fee cap, remaining after and
  // the same-wallet preparation inputs/change).
  const confirmRows = [];
  confirmRows.push(krow("Bond amount", esc(fmtAtomsZ0(bondAtoms))));
  confirmRows.push(krow("Bond fee", esc(fmtAtomsZ0(fv.bondFee))));
  if (fv.prepShown) confirmRows.push(krow("Preparation fee" + (fv.prepFloor != null && Number(fv.prepFloor) > 0 ? " (incl. chain fee floor " + esc(fmtAtomsZ0(fv.prepFloor)) + ")" : ""), esc(fmtAtomsZ0(fv.prepFeeShown != null ? fv.prepFeeShown : 0))));
  if (fv.mergeShown) confirmRows.push(krow("Merge fees" + (Number(fv.mergeCount) > 0 ? " (" + esc(String(fv.mergeCount)) + " merge" + (Number(fv.mergeCount) === 1 ? "" : "s") + (fv.mergeInputTotal != null ? ", inputs " + esc(fmtAtomsZ0(fv.mergeInputTotal)) : "") + (fv.mergeFloor != null && Number(fv.mergeFloor) > 0 ? ", chain fee floor " + esc(fmtAtomsZ0(fv.mergeFloor)) : "") + ")" : ""), esc(fmtAtomsZ0(fv.mergeFee != null ? fv.mergeFee : 0))));
  confirmRows.push(krow("TOTAL fee", `<b>${esc(fmtAtomsZ0(fv.totalFee))}</b>`));
  confirmRows.push(krow("Fee limit", esc(fmtAtomsZ0(fv.feeLimit))));
  confirmRows.push(krow("Max total fee cap", esc(fmtAtomsZ0(fv.maxTotalFee))));
  confirmRows.push(krow("Remaining spendable after", esc(fmtAtomsZ0(pv.remainingAfterAtoms))));
  if (fv.prepShown) {
    if (ps.count != null) confirmRows.push(krow("Preparing inputs", esc(String(ps.count) + " input note" + (Number(ps.count) === 1 ? "" : "s") + (ps.total != null ? " totalling " + fmtAtomsZ0(ps.total) : ""))));
    if (fv.prepToSelf != null) confirmRows.push(krow("To-self payment", esc(fmtAtomsZ0(fv.prepToSelf)) + " to this wallet only"));
    if (fv.prepChange != null) confirmRows.push(krow("Change to this wallet", esc(fmtAtomsZ0(fv.prepChange))));
  }
  const overNote = fv.overLimit ? `<p class="note mt8" id="cfFeeOver"><b>Total fee exceeds the fee limit</b> — the total fee of ${esc(fmtAtomsZ0(fv.totalFee))} is above the fee limit of ${esc(fmtAtomsZ0(fv.feeLimit))}. Confirm only if you accept the disclosed fee; a validated Phase 3 plan above the fee limit is refused by the backend.</p>` : "";
  const body = `<p>Create one automatic bond of <b>${esc(fmtAtomsZ0(bondAtoms))}</b> owned by this wallet?</p>
    <div class="rows tight">
      ${confirmRows.join("")}
    </div>
    ${pv.prepRequired ? `<p class="note mt8">Same-wallet preparation: moves ${esc(fmtAtomsZ0(bondAtoms))} into one note for this wallet only — no external payment.${ps.total != null ? " Inputs totalling " + esc(fmtAtomsZ0(ps.total)) + " are spent; the to-self payment and any change return to this wallet." : ""}</p>` : ""}
    ${pv.disclosure ? `<p class="note mt8">${esc(pv.disclosure)}</p>` : ""}
    ${overNote}
    <p class="note mt8">Funds leave spendable balance and are locked in the bond(s); unbonding exits 7 epochs after the request epoch. The wallet relocks after the bond is created.</p>`;
  const ok = await confirmDlg({ title: "Confirm automatic bond", icon: "layers", danger: true, confirmText: "Confirm & create bond", cancelText: "Cancel", body });
  if (!ok) {
    renderAutoStakeModal();
    return;
  }
  m.loading = true;
  m.error = "";
  renderAutoStakeModal();
  // Payload: only run_id (when the backend prepared one), the informational allow_preparation
  // acknowledgement and the owner's fee confirmation. Fees, send_fee, max_fee_atoms and paths are
  // never sent (the server rejects them).
  const wantsFeeConfirm = (pv.totalFeeAtoms != null && Number(pv.totalFeeAtoms) > 0) || m.feeDisclosure === true || String(m.disclosureText || "").trim() !== "" || pv.feeDisclosure === true || pv.ownerConfirmedFeeRequired === true;
  const runId = m.runId || (pv.runId != null ? pv.runId : "");
  const payload = { allow_preparation: true };
  if (runId) payload.run_id = String(runId);
  if (wantsFeeConfirm) payload.owner_confirmed_fee = true;
  let res = null;
  try {
    res = await postJ("/api/autostake/approve/commit", payload);
  } catch (e) {
    const msg = String((e && e.message) || "");
    m.loading = false;
    if (/reauth required/i.test(msg)) {
      // Fresh window expired: authenticate again and retry PREPARE only (never auto-commit).
      m.preview = null;
      m.previewRes = null;
      m.approvalRequired = false;
      m.previewChanged = false;
      renderAutoStakeModal();
      const ok2 = await reauth("Confirm your wallet passphrase again to refresh the automatic bond preview.");
      if (ok2) return await asPrepareRequest(false);
      renderAutoStakeModal();
      return;
    }
    if (/changed|no longer eligible|proposal cancelled/i.test(msg)) {
      // Inputs or fees changed on the backend: a new fresh approval is required; never auto-commit.
      m.preview = null;
      m.previewRes = null;
      m.approvalRequired = false;
      m.previewChanged = true;
      m.changed = true;
      m.error = msg;
      renderAutoStakeModal();
      try {
        await refreshAuxStatus();
      } catch (e2) {}
      renderView(false);
      return;
    }
    m.error = (e && e.code === "http_404") || /Unexpected response|\(404\)|not found/i.test(msg) ? "Not available in this preview" : msg || "Could not create the bond";
    renderAutoStakeModal();
    return;
  }
  m.loading = false;
  m.preview = null;
  m.previewRes = null;
  m.approvalRequired = false;
  m.previewChanged = false;
  m.changed = false;
  m.intentId = res && res.intent_id != null ? res.intent_id : m.intentId;
  // Phase 3 commit response states: submitting (normal), pending, prep_paid, unknown (and, for
  // an older/legacy engine, its own resolved state). Keep the intent id and the submitted
  // summary; never auto-retry the bond.
  const cstate = String((res && res.state) || "").toLowerCase().trim();
  const cphase = String((res && (res.approval_phase || res.pending_state)) || "").toLowerCase().trim();
  S.autoPendingUntil = Date.now() + 120000;
  S.autoIntentId = m.intentId;
  S.autoCommit = { intentId: m.intentId, runId: runId ? String(runId) : "", planDigest: pv.planDigest != null ? String(pv.planDigest) : "", totalFeeAtoms: pv.totalFeeAtoms != null ? pv.totalFeeAtoms : null, state: cstate, at: Date.now() };
  closeOverlay(true);
  if (cstate === "prep_paid" || cstate === "prep_paid_bond_missing" || cphase === "prep_paid_bond_missing") {
    toast("Preparing payment submitted — no bond recorded yet: reconcile or review the unresolved intent", "bad", 5200);
  } else if (cstate === "unknown" || cphase === "unknown") {
    toast("Bond submission outcome unknown — reconcile before any retry; no replacement bond will be created", "bad", 5200);
  } else if (cstate === "failed") {
    toast("Automatic bond failed — no bond was created", "bad", 5200);
  } else {
    toast("Automatic bond submitted — pending confirmation", "ok", 3600);
  }
  try {
    await refreshStatus(true);
  } catch (e) {}
  startAutoPoll();
}
let autoPollTimer = null;
function stopAutoPoll() {
  if (autoPollTimer) {
    try {
      clearInterval(autoPollTimer);
    } catch (e) {}
    autoPollTimer = null;
  }
}
/* Phase 3 poll stop states: resolved (confirmed / failed / waiting / off / paused) or unresolved
   (unknown / prep_paid / conflict — surfaced immediately with the #asUnresolved recovery block). */
function autoPollStopKey(k) {
  return k === "confirmed" || k === "failed" || k === "waiting" || k === "off" || k === "paused" || k === "unknown" || k === "prep_paid" || k === "conflict";
}
/* After a commit, poll /api/autostake/status until the submitted intent resolves (confirmed,
   failed, waiting, off or paused), becomes unresolved (unknown / prep_paid / conflict) or the
   timeout passes, updating the Staking card meanwhile. A fresh Proposal queued after the bond
   resolved also stops the poll. Each tick refreshes the aux status (and re-renders the card so
   #asUnresolved appears immediately); never retries or re-signs anything. */
function startAutoPoll() {
  stopAutoPoll();
  const t0 = Date.now();
  let surfaced = false;
  autoPollTimer = setInterval(async () => {
    if (document.hidden) return;
    try {
      await refreshAuxStatus();
    } catch (e) {}
    try {
      renderView(false);
    } catch (e) {}
    const a = autoStatus();
    const k = autoStateKey(a);
    const uk = autoUnresolvedInfo(a).key;
    const ps = String((a.pending && a.pending.state) || a.pending_state || "").toLowerCase().trim();
    const freshProposal = k === "approval" && (ps === "" || ps === "none" || ps === "proposed");
    const unresolvedNow = uk === "unknown" || uk === "prep_paid" || uk === "conflict";
    if (unresolvedNow && !surfaced) {
      surfaced = true;
      try {
        if (uk === "prep_paid") toast("Preparing payment submitted — bond missing: reconcile or dismiss the unresolved intent", "bad", 5200);
        else if (uk === "unknown") toast("Automatic bond outcome unknown — reconcile the intent before any retry", "bad", 5200);
        else toast("Manual conflict on the automatic bond intent — review the bond list and reconcile", "bad", 5200);
      } catch (e) {}
    }
    if (autoPollStopKey(k) || uk === "conflict" || freshProposal) {
      stopAutoPoll();
      try {
        await refreshStatus(true);
      } catch (e) {}
    } else if (Date.now() - t0 > 180000) {
      stopAutoPoll();
      try {
        await refreshStatus(true);
      } catch (e) {}
    }
  }, 1500);
}
/* Phase 3 recovery: reconcile an unresolved intent against the cached bonds list and wallet
   state (POST /api/autostake/reconcile). Read-only: never broadcasts, never creates a replacement
   bond. Refreshes the aux status + view and toasts the outcome. */
async function reconcileAutoStake() {
  if (S.autoBusy === true) return null;
  S.autoBusy = true;
  try {
    renderView(false);
  } catch (e) {}
  let res = null;
  let err = null;
  try {
    res = await postJ("/api/autostake/reconcile", {});
  } catch (e) {
    err = e;
  }
  S.autoBusy = false;
  if (err) {
    toastApiErr(err, "Could not reconcile the automatic bond intent");
    try {
      await refreshAuxStatus();
    } catch (e2) {}
    try {
      renderView(true);
    } catch (e3) {}
    return null;
  }
  try {
    await refreshAuxStatus();
  } catch (e) {}
  // The production reconcile route returns the reconciled status itself; if the follow-up status
  // GET could not reach the endpoint (fallback object without Phase 3 fields), use that status.
  const a2 = autoStatus();
  const refreshedLooksReal = !!S.auto && (S.auto.approval !== undefined || S.auto.pending_state !== undefined || S.auto.fee_atoms !== undefined);
  if (!refreshedLooksReal && res && typeof res === "object" && res.auto_state != null && res.pending !== undefined && a2.pending == null && res.pending != null) {
    S.auto = res;
  }
  const a3 = autoStatus();
  const info2 = autoUnresolvedInfo(a3);
  const outcome = res && res.outcome != null ? String(res.outcome).toLowerCase().trim() : "";
  let msg = "Reconcile finished";
  let kind = "info";
  if (info2.conflictText || info2.key === "conflict") {
    msg = "Manual conflict flagged — review the bond list before dismissing; nothing was confirmed automatically";
    kind = "bad";
  } else if (info2.key === "prep_paid") {
    msg = "Preparing payment paid, bond still missing — review the evidence; dismiss only when verified";
    kind = "bad";
  } else if (info2.key === "unknown") {
    msg = "Outcome still unknown — reconcile again when the node has the bond list; no replacement bond will be created";
    kind = "bad";
  } else if (outcome === "confirmed" || info2.key === "confirmed") {
    msg = "Bond confirmed — reconciled and counted once";
    kind = "ok";
  } else if (outcome === "failed" || info2.key === "failed") {
    msg = "Intent resolved as failed — no bond was created";
    kind = "ok";
  } else if (outcome === "pending" || info2.key === "pending" || info2.key === "broadcast" || info2.key === "submitting") {
    msg = "Still awaiting confirmation — reconcile again later; no replacement bond will be created";
    kind = "info";
  } else if (outcome === "nothing_pending" || !info2.show) {
    msg = "Nothing pending to reconcile";
    kind = "info";
  }
  toast(msg, kind, kind === "bad" ? 5200 : 3600);
  try {
    await refreshStatus(true);
  } catch (e) {
    try {
      renderView(true);
    } catch (e2) {}
  }
  return res;
}
/* Phase 3 recovery: dismiss an unresolved (unknown / prep_paid) intent ONLY with verified
   evidence that no bond was created (POST /api/autostake/dismiss). Never automatic, never a bond
   retry: requires the owner's explicit danger confirmation dialog AND fresh authentication
   before the server-side evidence check. */
async function dismissAutoStake() {
  if (S.autoBusy === true) return null;
  const a = autoStatus();
  const info = autoUnresolvedInfo(a);
  if (!info.show) return null;
  if (!info.canDismiss) {
    toast("Dismiss unavailable: " + (info.dismissReason || "verified evidence that no bond was created is missing"), "bad", 5200);
    return null;
  }
  const intentId = info.intentId;
  if (intentId == null) {
    toast("Dismiss unavailable — no pending intent id reported", "bad", 4200);
    return null;
  }
  const ap = info.ap || {};
  const prepFee = autoNum(ap.prep_fee_atoms);
  const mergeFee = autoNum(ap.merge_fee_atoms);
  const feesPaid = autoNum(ap.fees_paid_atoms != null ? ap.fees_paid_atoms : ap.result_fees_paid_atoms);
  const prepToSelf = autoNum(ap.prep_to_self_atoms);
  const dismissRows = [];
  dismissRows.push(krow("Intent", `<b>#${esc(String(intentId))}</b>`));
  dismissRows.push(krow("Evidence status", esc(info.label || info.key)));
  if (feesPaid != null) dismissRows.push(krow("Fees already paid (burned)", esc(fmtAtomsZ0(feesPaid))));
  if (prepFee != null && prepFee > 0) dismissRows.push(krow("Preparation fee (part of the fees paid)", esc(fmtAtomsZ0(prepFee))));
  if (mergeFee != null && mergeFee > 0) dismissRows.push(krow("Merge fees (part of the fees paid)", esc(fmtAtomsZ0(mergeFee))));
  if (prepToSelf != null && prepToSelf > 0) dismissRows.push(krow("Returned to this wallet", esc(fmtAtomsZ0(prepToSelf)) + " (same-wallet funds return minus the burned fees)"));
  const body = `<p>Dismiss the unresolved automatic bond intent <b>#${esc(String(intentId))}</b>?</p>
    <div class="rows tight">${dismissRows.join("")}</div>
    <p class="note mt8"><b>Only dismiss when no bond can exist.</b> The server re-checks the fresh cached bonds list (no new 100 Z0 bond) and the stake result or a passed creation deadline before it accepts the dismissal; if that evidence is missing it refuses and the intent stays unresolved.</p>
    <p class="note mt8">Money already paid: ${feesPaid != null && feesPaid > 0 ? "fees of " + esc(fmtAtomsZ0(feesPaid)) + " were burned and are not recoverable" : "no fees were paid"}. Same-wallet preparing/merge payment funds are returned to this wallet minus those fees. Dismissal never creates a replacement bond and never re-signs; if a bond for this intent appears later it is surfaced as a late bond and counted once.</p>`;
  const ok = await confirmDlg({ title: "Dismiss unresolved bond intent", icon: "alert", danger: true, confirmText: "Dismiss proposal", cancelText: "Cancel", body });
  if (!ok) {
    renderView(false);
    return null;
  }
  let authed = false;
  try {
    authed = await reauth("Dismiss the unresolved automatic bond intent? Confirm your wallet passphrase. This does not create a bond.");
  } catch (e) {
    authed = false;
  }
  if (!authed) {
    toast("Dismissal cancelled — fresh authentication not given", "info");
    renderView(false);
    return null;
  }
  S.autoBusy = true;
  try {
    renderView(false);
  } catch (e) {}
  let res = null;
  try {
    res = await postJ("/api/autostake/dismiss", { intent_id: intentId, confirm: true });
  } catch (e) {
    S.autoBusy = false;
    toastApiErr(e, "Could not dismiss the unresolved bond intent");
    try {
      await refreshAuxStatus();
    } catch (e2) {}
    try {
      await refreshStatus(true);
    } catch (e3) {
      try {
        renderView(true);
      } catch (e4) {}
    }
    return null;
  }
  S.autoBusy = false;
  const dstate = res && res.dismissed_state != null ? String(res.dismissed_state).toLowerCase() : "";
  if (dstate === "failed") toast("Intent dismissed — recorded as failed; no bond was created and no money moved", "ok", 4200);
  else if (dstate === "dismissed") toast("Proposal dismissed — fees already paid stay burned; no replacement bond will be created", "ok", 4200);
  else toast("Proposal dismissed", "ok", 3600);
  try {
    await refreshAuxStatus();
  } catch (e) {}
  try {
    await refreshStatus(true);
  } catch (e) {
    try {
      renderView(true);
    } catch (e2) {}
  }
  return res;
}
function toggleAutoStake() {
  const a = autoStatus();
  return setAutoStake(!(a.auto === true));
}
async function revokeAutoStake() {
  const a = autoStatus();
  if (a.auto === true) return setAutoStake(false);
  if (a.authorised !== true) return;
  try {
    await postJ("/api/autostake/disable", {});
    toast("Automatic staking revoked — no new signatures", "ok");
  } catch (e) {
    toastApiErr(e, "Could not revoke automatic staking");
  }
  try {
    await refreshStatus(true);
  } catch (e) {
    renderView(true);
  }
}
/* Turning automatic staking on FIRST runs the fresh-auth flow (reauth modal); cancelling reverts
   the switch and sends nothing. On success POST /api/autostake/enable with the open-ended term
   and the fee limit from #asFeeLimit (default 0). Turning it off POSTs /api/autostake/disable. */
async function setAutoStake(on) {
  on = !!on;
  const a = autoStatus();
  const cur = a.auto === true;
  if (on === cur) return;
  if (on) {
    const feeDef = a.max_fee_atoms != null && isFinite(Number(a.max_fee_atoms)) ? atomsDecimalText(a.max_fee_atoms) : "0";
    const rawFee = S.forms["as.fee"] !== undefined && String(S.forms["as.fee"]).trim() !== "" ? String(S.forms["as.fee"]).trim() : feeDef || "0";
    const feeAtoms = z0ToAtomsExact(rawFee);
    if (feeAtoms == null) {
      toast("Enter a fee limit in Z0 with up to 8 decimals", "bad");
      return;
    }
    const ok = await reauth("Enable automatic staking for this wallet? Confirm your wallet passphrase. A 100 Z0 bond is proposed whenever confirmed spendable funds reach 110 Z0; nothing is ever signed while spending is locked.");
    if (!ok) {
      toast("Automatic staking not enabled — confirmation cancelled", "info");
      renderView(true);
      return;
    }
    try {
      const payload = { term: "open", max_fee_atoms: feeAtoms, max_fee_z0: atomsDecimalText(feeAtoms) || "0" };
      await withFresh(() => postJ("/api/autostake/enable", payload), "Enable automatic staking");
      delete S.forms["as.fee"];
      toast("Automatic staking enabled — open-ended term, 100 Z0 bonds", "ok");
    } catch (e) {
      toastApiErr(e, "Could not enable automatic staking");
    }
  } else {
    try {
      await postJ("/api/autostake/disable", {});
      toast("Automatic staking disabled — no new bonds will be proposed", "ok");
    } catch (e) {
      toastApiErr(e, "Could not disable automatic staking");
    }
  }
  try {
    await refreshStatus(true);
  } catch (e) {
    try {
      await refreshAuxStatus();
    } catch (e2) {}
    renderView(true);
  }
}
async function saveAutoFee() {
  const a = autoStatus();
  const raw = S.forms["as.fee"] !== undefined ? S.forms["as.fee"] : atomsDecimalText(a.max_fee_atoms != null ? a.max_fee_atoms : 0);
  const atoms = z0ToAtomsExact(raw);
  if (atoms == null) {
    toast("Enter a fee limit in Z0 with up to 8 decimals", "bad");
    return;
  }
  const z0 = atomsDecimalText(atoms) || "0";
  const ok = await reauth("Change the automatic staking fee limit? Confirm your wallet passphrase.");
  if (!ok) {
    renderView(true);
    return;
  }
  try {
    try {
      await postJ("/api/autostake/fee", { max_fee_atoms: atoms, max_fee_z0: z0 });
    } catch (e) {
      const msg = String((e && e.message) || "");
      // Backends without a separate fee endpoint accept the limit through enable (same term).
      if (/Unexpected response|\(404\)|http_404|not found/i.test(msg) && a.auto === true) await postJ("/api/autostake/enable", { term: a.term || "open", max_fee_atoms: atoms, max_fee_z0: z0 });
      else throw e;
    }
    delete S.forms["as.fee"];
    toast("Fee limit saved: " + z0 + " Z0", "ok");
  } catch (e) {
    toastApiErr(e, "Could not save the fee limit");
  }
  try {
    await refreshStatus(true);
  } catch (e) {
    renderView(true);
  }
}

/* ---- Live balances while locked: read-only full view key monitoring (Settings -> Wallet) ---- */
function watchFallbackFromForm() {
  const w = watchStatus();
  const cur = w.fallback_seconds != null && isFinite(Number(w.fallback_seconds)) ? Math.round(Number(w.fallback_seconds)) : 60;
  const raw = S.forms["watch.fallback"] !== undefined && String(S.forms["watch.fallback"]).trim() !== "" ? String(S.forms["watch.fallback"]).trim() : String(cur);
  if (!/^\d+$/.test(raw)) return null;
  const n = Number(raw);
  if (!isFinite(n) || n < 30 || n > 600) return null;
  return Math.round(n);
}
function toggleWatch() {
  return setWatch(!(watchStatus().watch === true));
}
/* v3.2.0 Phase 1: fresh authentication for the live-balance enrolment in the Android app.
   /api/auth/fresh needs the spending session unlocked, so when it is locked this helper asks
   for the wallet passphrase (or the existing device-lock unseal flow) and unlocks it for this
   gesture only: it resolves { ok:true, unlockedHere:true } and the caller locks again when the
   enrolment is finished. Cancelling sends nothing ({ ok:false }). */
function watchFreshAuth(reason) {
  return new Promise((resolve) => {
    let done = false;
    let unlockedHere = false;
    const finish = (ok) => {
      if (done) return;
      done = true;
      S.reauthPending = false;
      overlayOnClose = null;
      closeOverlay(true);
      resolve({ ok: !!ok, unlockedHere: !!unlockedHere });
    };
    const canDev = nativeHas("unsealPassphrase") && nativeSealed();
    openOverlay(
      `${modalHead("Confirm it's you", "shield", esc(reason || "Enter your wallet passphrase again to continue."))}
       <div class="modal-body">
         <div class="field"><label for="reauthPass">Wallet passphrase</label><input id="reauthPass" class="input" type="password" autocomplete="current-password" onkeydown="if(event.key==='Enter')window.__reauthGo()"></div>
         <div class="note" id="reauthErr" style="color:var(--red);min-height:18px;margin-top:8px"></div>
         <div class="note">${icon("info", "sm")} The spending session is locked: this unlocks it for the enrolment only and locks it again right afterwards. A confirmation lasts 2 minutes and is never stored in plaintext.</div>
       </div>
       <div class="modal-foot">${canDev ? `<button class="btn btn-soft" onclick="window.__reauthDev()">${icon("shield-plain")}Use device lock</button>` : ""}<span class="sp"></span><button class="btn btn-ghost" onclick="window.__reauthDone(false)">Cancel</button><button class="btn btn-primary" id="reauthGo" onclick="window.__reauthGo()">${icon("check")}Confirm</button></div>`,
      "narrow"
    );
    overlayOnClose = () => finish(false);
    window.__reauthDone = finish;
    const unlockGo = async (pass) => {
      try {
        await postJ("/api/wallet/unlock", { passphrase: pass });
        unlockedHere = true;
        S.forms["wu.pass"] = "";
        S.freshUntil = Date.now() / 1000 + 120;
        finish(true);
      } catch (e) {
        S.reauthPending = false;
        const btn = $("reauthGo");
        if (btn) btn.disabled = false;
        const el = $("reauthErr");
        if (el) el.textContent = e.message;
      }
    };
    window.__reauthGo = async () => {
      const inp = $("reauthPass");
      const pass = inp ? inp.value : "";
      if (!pass) {
        $("reauthErr").textContent = "Enter the wallet passphrase.";
        return;
      }
      const btn = $("reauthGo");
      if (btn) btn.disabled = true;
      await unlockGo(pass);
    };
    window.__reauthDev = () => {
      if (!canDev) return;
      S.reauthPending = true;
      try {
        Z0Native.unsealPassphrase();
      } catch (e) {
        S.reauthPending = false;
      }
    };
    window.__reauthWithPass = async (pass) => {
      const btn = $("reauthGo");
      if (btn) btn.disabled = true;
      await unlockGo(pass || "");
    };
  });
}
/* Call the synchronous Z0Native.watchEnrol bridge method and parse its JSON reply. Never throws. */
async function watchEnrolBridge(secs) {
  let raw = null;
  try {
    raw = await Promise.resolve(Z0Native.watchEnrol(String(secs)));
  } catch (e) {
    raw = null;
  }
  let j = null;
  if (typeof raw === "string" && raw) {
    try {
      j = JSON.parse(raw);
    } catch (e) {}
  } else if (raw && typeof raw === "object") j = raw;
  return j && typeof j === "object" ? j : { ok: false, code: "enroll_failed", error: "The app did not answer the enrolment request." };
}
/* Native enrolment: confirm (unlocking first when spending is locked), run Z0Native.watchEnrol,
   retry once after a reauth_required answer, and relock when this gesture unlocked the session.
   The watch-wallet passphrase is generated, sent and sealed inside the app; the page never sees it. */
async function watchNativeEnrol(secs) {
  let unlockedHere = false;
  const ws = walletState();
  if (ws.unlocked === true) {
    const ok = await reauth("Enable live balances while locked? Confirm your wallet passphrase. Read-only monitoring uses the official full view key and never gets spending keys.");
    if (!ok) {
      toast("Live balances not enabled — confirmation cancelled", "info");
      renderView(true);
      return false;
    }
  } else {
    const a = await watchFreshAuth("Enable live balances while locked? Enter your wallet passphrase to confirm. Read-only monitoring uses the official full view key and never gets spending keys.");
    if (!a.ok) {
      toast("Live balances not enabled — confirmation cancelled", "info");
      renderView(true);
      return false;
    }
    unlockedHere = !!a.unlockedHere;
    if (unlockedHere) {
      try {
        await refreshStatus(true);
      } catch (e) {}
    }
  }
  let res = null;
  try {
    try {
      res = await watchEnrolBridge(secs);
      if (res && res.code === "reauth_required") {
        // The 120 s fresh window expired between the confirmation and the enrolment: confirm once more.
        let again = { ok: false, unlockedHere: false };
        if (walletState().unlocked === true) again = { ok: await reauth("Confirm your wallet passphrase again to finish enabling live balances."), unlockedHere: false };
        else again = await watchFreshAuth("Confirm your wallet passphrase again to finish enabling live balances.");
        if (!again.ok) {
          toast("Live balances not enabled — confirmation cancelled", "info");
          res = { ok: false, code: "cancelled" };
        } else {
          if (again.unlockedHere) {
            unlockedHere = true;
            try {
              await refreshStatus(true);
            } catch (e) {}
          }
          res = await watchEnrolBridge(secs);
        }
      }
    } catch (e) {
      res = { ok: false, code: "enroll_failed", error: String((e && e.message) || "Live-balance enrolment failed") };
    }
    if (res && res.ok) {
      // Populate the separately verified bond cache WHILE the enrolment session is still
      // unlocked (review fix: the relock below used to run first, so this background refresh hit
      // a locked wallet and left a red "wallet is locked" banner in Staking). Best effort: never
      // surfaces a banner error for this background refresh.
      if (walletState().unlocked === true && walletState().mode === "full") {
        const hadBondsErr = S.bondsErr || "";
        try {
          await ensureBonds(true);
        } catch (e) {}
        // A background refresh after enrolment must never leave a red banner; a manual Refresh
        // later reports real errors as usual.
        if (S.bondsErr && S.bondsErr !== hadBondsErr) S.bondsErr = hadBondsErr;
      }
    }
  } finally {
    if (unlockedHere) {
      // This gesture unlocked the spending session only for the enrolment: lock it again.
      try {
        await postJ("/api/wallet/lock", {});
        S.extra = {};
        S.walletAt = 0;
      } catch (e) {}
    }
  }
  if (res && res.ok) {
    delete S.forms["watch.fallback"];
    toast("Live balances while locked enabled", "ok");
    return true;
  }
  const code = res && res.code ? String(res.code) : "";
  if (code === "cancelled") return false;
  if (code === "reauth_required") toast("Confirmation expired — tap the switch again to enable live balances", "bad", 3600);
  else if (code === "invalid_fallback") toast("Fallback interval must be between 30 and 600 seconds", "bad");
  else toastApiErr({ message: (res && res.error) || "Could not enable live balances" }, "Could not enable live balances");
  return false;
}
/* Native revoke: the app disables monitoring, wipes the sealed watch material and stops the
   watch-only scanner. Falls back to the dashboard route when the bridge reports a partial result. */
async function watchNativeRevoke() {
  let raw = null;
  try {
    raw = await Promise.resolve(Z0Native.watchRevoke());
  } catch (e) {
    raw = null;
  }
  let j = null;
  if (typeof raw === "string" && raw) {
    try {
      j = JSON.parse(raw);
    } catch (e) {}
  } else if (raw && typeof raw === "object") j = raw;
  if (j && j.ok) {
    toast("Live balances while locked disabled — monitor access removed", "ok");
    return true;
  }
  try {
    await postJ("/api/watch/disable", {});
    toast("Live balances while locked disabled — monitor access removed", "ok");
    return true;
  } catch (e) {
    toastApiErr(e, (j && j.error) || "Could not disable live balances");
    return false;
  }
}
/* Enabling (and changing the interval while enabled) requires the fresh-auth flow; cancelling
   sends nothing and leaves the switch unchanged. Disabling removes access immediately. In the
   Android app the enable/revoke go through Z0Native.watchEnrol/watchRevoke (the view material is
   enrolled and sealed on the device); in a normal browser the existing dashboard routes are used. */
async function setWatch(on) {
  on = !!on;
  const cur = watchStatus().watch === true;
  if (on === cur) return;
  if (on) {
    const secs = watchFallbackFromForm();
    if (secs == null) {
      toast("Fallback interval must be between 30 and 600 seconds", "bad");
      return;
    }
    if (nativeHas("watchEnrol")) {
      await watchNativeEnrol(secs);
    } else {
      const ok = await reauth("Enable live balances while locked? Confirm your wallet passphrase. Read-only monitoring uses the official full view key and never gets spending keys.");
      if (!ok) {
        toast("Live balances not enabled — confirmation cancelled", "info");
        renderView(true);
        return;
      }
      try {
        await withFresh(() => postJ("/api/watch/enable", { fallback_seconds: secs }), "Enable live balances while locked");
        delete S.forms["watch.fallback"];
        toast("Live balances while locked enabled", "ok");
      } catch (e) {
        toastApiErr(e, "Could not enable live balances");
      }
    }
  } else {
    if (nativeHas("watchRevoke")) {
      await watchNativeRevoke();
    } else {
      try {
        await postJ("/api/watch/disable", {});
        toast("Live balances while locked disabled — monitor access removed", "ok");
      } catch (e) {
        toastApiErr(e, "Could not disable live balances");
      }
    }
  }
  try {
    await refreshStatus(true);
  } catch (e) {
    try {
      await refreshAuxStatus();
    } catch (e2) {}
    renderView(true);
  }
}
async function saveWatchFallback() {
  const secs = watchFallbackFromForm();
  if (secs == null) {
    toast("Fallback interval must be between 30 and 600 seconds", "bad");
    return;
  }
  if (watchStatus().watch !== true) {
    S.forms["watch.fallback"] = String(secs);
    toast("Fallback interval saved — it applies when live balances are enabled", "ok");
    renderView(true);
    return;
  }
  const ok = await reauth("Change the live-balance fallback scan interval? Confirm your wallet passphrase.");
  if (!ok) {
    renderView(true);
    return;
  }
  try {
    await withFresh(() => postJ("/api/watch/enable", { fallback_seconds: secs }), "Change the live-balance fallback interval");
    delete S.forms["watch.fallback"];
    toast("Fallback interval saved: " + secs + " seconds", "ok");
  } catch (e) {
    toastApiErr(e, "Could not save the fallback interval");
  }
  try {
    await refreshStatus(true);
  } catch (e) {
    renderView(true);
  }
}
/* Honest read-only scanner status from the live-balance status object: "ready" only when the
   scanner has produced a full-view snapshot (live/catching-up); "not ready" when enabled but no
   snapshot exists yet (view_level unreadable/unavailable or no heights). Never fabricates one. */
function watchScannerStatusNow() {
  const w = watchStatus();
  if (w.watch !== true) return { tone: "neutral", ready: false, text: "Off — the read-only scanner is not running" };
  if (!S.connected) return { tone: "warn", ready: false, text: "Scanner status unavailable — connection to the dashboard lost" };
  const lvl = String(w.view_level || "").toLowerCase();
  const state = String(w.balance_state || "").toLowerCase();
  const ind = String(w.indicator || "").toLowerCase();
  const sc = snapNum(w.scan_height);
  const nh = snapNum(w.node_height);
  const hasSnap = lvl === "full" && state !== "unavailable" && sc != null && sc > 0 && nh != null && nh > 0;
  if (!hasSnap) {
    // snapshot_missing (additive status field): no snapshot file exists yet (normal while the
    // first full scan runs) vs an existing snapshot that is unreadable/corrupt (revoke advice).
    const why = w.snapshot_missing === true ? "no full-view snapshot yet" : lvl === "unreadable" ? "view data is unreadable" : lvl === "incoming" ? "incoming-only view is not exact" : "no full-view snapshot yet";
    return { tone: "bad", ready: false, text: "Scanner not ready — " + why };
  }
  if (state === "live" && (ind === "green" || ind === "")) return { tone: "ok", ready: true, text: "Scanner ready — live full-view snapshot at height " + fmtN(sc) };
  if (state === "stale") return { tone: "warn", ready: true, text: "Scanner ready — catching up or stale snapshot (scan " + fmtN(sc) + " of node " + fmtN(nh) + ")" };
  return { tone: "warn", ready: true, text: "Scanner ready — " + snapStateLabel(state) + " snapshot (scan " + fmtN(sc) + " of node " + fmtN(nh) + ")" };
}
/* Live snapshot extras shown while monitoring is enabled: bonds / staking rewards from the
   separately verified bond cache (with honest provenance; unavailable is never shown as zero),
   unclaimed reward-account diagnostics, and the recent incoming transaction history. Every
   dynamic value is escaped; amounts are exact integer atoms. */
function watchLiveSectionHtml() {
  const w = watchStatus();
  if (w.watch !== true) return "";
  if (!S.connected) {
    return `<div class="note mt8" id="watchLiveUnavailable">Live snapshot details are unavailable while the connection to the dashboard is lost.</div>`;
  }
  const live = String(w.balance_state || "").toLowerCase() === "live";
  const bs = String(w.bonds_source || "");
  const known = live && w.bonds_known !== false && bs !== "unknown" && bs !== "unavailable" && snapAtoms(w.bonded_atoms) != null;
  const unavail = "Unavailable";
  const bondedTxt = known ? fmtAtomsZ0(w.bonded_atoms) : live ? unavail : "—";
  const bondCountTxt = known && snapAtoms(w.bond_count) != null ? fmtN(snapNum(w.bond_count)) : live ? unavail : "—";
  const stakingTxt = known && snapAtoms(w.staking_rewards_atoms) != null ? fmtAtomsZ0(w.staking_rewards_atoms) : live ? unavail : "—";
  let cacheTxt;
  if (!live) cacheTxt = "Shown only for a Live snapshot";
  else if (known) cacheTxt = bs === "verified_cache" || bs === "" ? "Verified bond cache (run/wallet.bonds.json)" : bs;
  else cacheTxt = "Unavailable — verified bond cache absent or stale; unlock and refresh bonds in Staking";
  const cacheBits = [];
  const ca = snapNum(w.bond_cache_at);
  const ch = snapNum(w.bond_cache_height);
  if (live && known && ca != null && ca > 0) cacheBits.push("updated " + fmtAgo(ca));
  if (live && known && ch != null && ch > 0) cacheBits.push("cache height " + fmtN(ch));
  const cacheFull = cacheTxt + (cacheBits.length ? " · " + cacheBits.join(" · ") : "");
  const rw = w.rewards && typeof w.rewards === "object" ? w.rewards : null;
  let rwTxt;
  if (!live) rwTxt = "Shown only for a Live snapshot";
  else if (!rw) rwTxt = "Unavailable — not reported by the scanner";
  else if (rw.supported === false) rwTxt = "Not supported on this network";
  else if (rw.registered === false) rwTxt = "Reward account not registered";
  else rwTxt = "Claimable " + fmtAtomsZ0(rw.claimable_atoms) + " of " + fmtAtomsZ0(rw.total_atoms) + " unclaimed (diagnostics only — never part of the balance)";
  const trs = Array.isArray(w.transfers) ? w.transfers : [];
  let histHtml;
  if (!live) {
    histHtml = `<div class="note mt8" id="watchHistoryEmpty">Recent transaction history is shown only for a Live snapshot.</div>`;
  } else if (!trs.length) {
    histHtml = `<div class="note mt8" id="watchHistoryEmpty">No incoming transactions in the live snapshot.</div>`;
  } else {
    const rows = trs
      .slice(0, 100)
      .map((t) => {
        const side = String((t && (t.type || t.direction)) || "").toLowerCase() === "out" ? "Sent" : "Received";
        const kind = String((t && t.kind) || "unknown");
        const amt = fmtAtomsZ0(t && t.amount_atoms);
        const h = t && t.height != null && snapNum(t.height) != null ? fmtN(snapNum(t.height)) : "—";
        const conf = t && t.confirmations != null && snapNum(t.confirmations) != null ? fmtN(snapNum(t.confirmations)) : "—";
        const flags = [];
        if (t && t.final === true) flags.push("final");
        if (t && t.spent === true) flags.push("spent");
        else flags.push("unspent");
        return `<tr><td>${esc(side)}</td><td>${esc(kind)}</td><td class="num">${esc(amt)}</td><td class="num">${esc(h)}</td><td class="num">${esc(conf)}</td><td>${esc(flags.join(" · "))}</td></tr>`;
      })
      .join("");
    histHtml = `<div class="table-wrap mt8" id="watchHistoryList"><table class="tbl" aria-label="Recent incoming transactions from the live snapshot"><thead><tr><th>Direction</th><th>Kind</th><th class="num">Amount</th><th class="num">Height</th><th class="num">Confirmations</th><th>Status</th></tr></thead><tbody>${rows}</tbody></table></div>`;
  }
  return `<div id="watchLiveData" class="mt12">
    <div class="rows tight">
      ${krow("Bonded (verified bond cache)", `<span id="watchBondedValue">${esc(bondedTxt)}</span>`)}
      ${krow("Bonds", `<span id="watchBondCountValue">${esc(bondCountTxt)}</span>`)}
      ${krow("Staking rewards (claimed)", `<span id="watchStakingValue">${esc(stakingTxt)}</span>`)}
      ${krow("Bond cache source", `<span id="watchBondSource">${esc(cacheFull)}</span>`)}
      ${krow("Unclaimed reward account", `<span id="watchRewardsText">${esc(rwTxt)}</span>`)}
    </div>
    <div class="note mt8" id="watchHistoryNote">Recent incoming transactions from the read-only live snapshot (exact amounts; no addresses are included).</div>
    <div id="watchHistory">${histHtml}</div>
  </div>`;
}
function liveBalancesCardHtml() {
  const w = watchStatus();
  const on = w.watch === true;
  const fb = w.fallback_seconds != null && isFinite(Number(w.fallback_seconds)) ? Math.round(Number(w.fallback_seconds)) : 60;
  const fbVal = formOr("watch.fallback", String(fb));
  const snap = balanceSnapshot();
  const scn = watchScannerStatusNow();
  const stLine = on ? snap.stateLabel + " · " + snap.indicatorText + (snap.statusText ? " — " + snap.statusText : "") : "Off — balances come from the unlocked wallet session only (cached snapshot while locked).";
  return `<div class="card mt16" id="liveBalancesCard">
    <div class="card-h"><div class="card-ic blue">${icon("eye")}</div><h2>Live balances while locked</h2><span class="sp"></span><span class="chip ${snap.tone}" id="watchStateChip">${esc(snap.stateLabel)}</span></div>
    <div class="lrow wrap">
      <div class="lr-ic neutral">${icon("eye")}</div>
      <div class="lr-main"><div class="lr-t">Live balances while locked (read-only full view key)</div><div class="lr-s">Show the exact wallet balance on Overview, Wallet, Staking and Rewards while spending stays locked. Off by default.</div></div>
      <div class="lr-right"><button type="button" class="switch ${on ? "on" : ""}" id="setWatch" role="switch" aria-checked="${on}" aria-label="Live balances while locked" onclick="toggleWatch()"></button></div>
    </div>
    <div class="rows tight mt12">
      ${krow("Status", `<span id="watchStateText">${esc(stLine)}</span>`)}
      ${krow("Read-only scanner", `<span id="watchScannerState" class="chip ${scn.tone}">${esc(scn.text)}</span>`)}
      ${krow("Fallback scan interval (seconds)", `<div class="rowf as-inline"><input id="setWatchFallback" class="input as-num" type="number" min="30" max="600" step="1" inputmode="numeric" aria-label="Fallback scan interval in seconds" value="${esc(fbVal)}" oninput="S.forms['watch.fallback']=this.value"><button type="button" class="btn btn-soft btn-sm" id="setWatchFallbackSave" onclick="saveWatchFallback()">${icon("check")}Save interval</button></div>`)}
    </div>
    ${watchLiveSectionHtml()}
    ${on ? `<div class="rowf mt12"><button type="button" class="btn btn-ghost" id="watchRevoke" onclick="setWatch(false)">${icon("trash")}Revoke live-balance access</button></div>` : ""}
    <div class="note mt8" id="watchHelp">Uses the official full view key capability, read-only: no spending keys are created or used, no spending RPC is called and there is no public RPC fallback. In the Android app enabling generates a separate watch-only wallet passphrase in the app, seals it with the device Keystore (run/watch.sealed, never exported, logged or notified) and runs an isolated watch-only z0-wallet-rpc (127.0.0.1:9941) that writes the snapshot; the page never sees the passphrase or the view key. Opting out stops that scanner and wipes the sealed material. Live (green) only with a healthy synced node and a fresh canonical full-view scan; yellow means catching up or cached; red means failed or disconnected. Bonds and staking rewards come from the separately verified bond cache and are shown as unavailable (never zero) when it is missing or stale. The same snapshot is shown consistently on Overview, Wallet, Staking and Rewards, and the eye stays closed while spending is locked.</div>
  </div>`;
}

/* ---- Wallet notifications (Settings -> Alerts) ---- */
const ALERT_KIND_TITLES = {
  deposit: "New deposit",
  mining_mature: "Mining reward matured",
  staking_mature: "Staking reward matured",
  bond_confirmed: "Bond created",
  bond_failed: "Automatic bond failed",
  monitor_failed: "Balance monitoring interrupted",
  mining_reward: "Mining reward received",
  staking_reward: "Staking reward received",
  autostake_proposal: "Automatic staking proposal ready",
  monitor_recovered: "Balance monitoring restored",
  mining_reward_matured: "Mining reward matured",
  staking_reward_matured: "Staking reward matured",
  bondconfirmed: "Bond created",
  bondfailed: "Automatic bond failed",
  monitorfailed: "Balance monitoring interrupted",
  miningreward: "Mining reward received",
  stakingreward: "Staking reward received",
  autostakeproposal: "Automatic staking proposal ready",
  monitorrecovered: "Balance monitoring restored",
  miningrewardmatured: "Mining reward matured",
  stakingrewardmatured: "Staking reward matured",
};
/* v3.2.0 Phase 2: the ten individual Wallet Notification categories (canonical alert kinds,
   the keys of POST /api/alerts/settings {"categories":{"<kind>":bool}}), grouped for display.
   Labels are the user-facing names; the sub line explains each event in plain words. */
const ALERT_CATEGORY_ROWS = [
  { k: "deposit", grp: "Payments", label: "Incoming payments", sub: "New deposits to your wallet" },
  { k: "mining_reward", grp: "Rewards", label: "Mining rewards", sub: "New mining rewards received" },
  { k: "mining_mature", grp: "Rewards", label: "Matured mining rewards", sub: "Mining rewards that became spendable" },
  { k: "staking_reward", grp: "Rewards", label: "Staking rewards", sub: "New staking rewards received" },
  { k: "staking_mature", grp: "Rewards", label: "Matured staking rewards", sub: "Staking rewards that became spendable" },
  { k: "autostake_proposal", grp: "Automatic staking", label: "Automatic staking proposals", sub: "A 100 Z0 bond proposal is waiting for your approval" },
  { k: "bond_confirmed", grp: "Automatic staking", label: "Successful bond creation", sub: "An automatic bond was confirmed" },
  { k: "bond_failed", grp: "Automatic staking", label: "Failed staking attempts", sub: "An automatic bond attempt failed" },
  { k: "monitor_failed", grp: "Monitoring", label: "Monitoring interruptions", sub: "Balance monitoring stopped or is failing" },
  { k: "monitor_recovered", grp: "Monitoring", label: "Monitoring recovery", sub: "Balance monitoring is live again" },
];
const ALERT_CATEGORY_GROUPS = ["Payments", "Rewards", "Automatic staking", "Monitoring"];
function alertEntryTitle(e) {
  if (typeof e === "string") return e;
  if (!e || typeof e !== "object") return "Wallet alert";
  if (e.title != null && String(e.title).trim()) return String(e.title);
  if (e.label != null && String(e.label).trim()) return String(e.label);
  const k = String(e.kind || e.type || e.event || "").toLowerCase();
  return ALERT_KIND_TITLES[k] || (k ? k.replace(/_/g, " ") : "Wallet alert");
}
function alertEntryTime(e) {
  if (!e || typeof e !== "object") return null;
  const t = e.at != null ? e.at : e.time != null ? e.time : e.ts != null ? e.ts : e.unix != null ? e.unix : e.timestamp != null ? e.timestamp : null;
  const n = snapNum(t);
  return n != null && n > 0 ? n : null;
}
function alertsHistoryDedup(list) {
  const out = [];
  const seen = {};
  (Array.isArray(list) ? list : []).forEach((e) => {
    const title = alertEntryTitle(e);
    const time = alertEntryTime(e);
    const key = e && typeof e === "object" && e.id != null ? "id:" + String(e.id) : "k:" + String((e && (e.kind || e.type || e.event)) || "") + "|" + title + "|" + String(time == null ? "" : time);
    if (seen[key]) return;
    seen[key] = true;
    out.push({ title: title, time: time });
  });
  return out;
}
/* Per-category switch rows: one .aswitch per canonical alert kind (ids alertCat_<kind>), grouped
   Payments / Rewards / Automatic staking / Monitoring. Only the master switch and these rows use
   the .aswitch class; the three legacy dashboard toast toggles above keep .switch, so the
   selftest's .switch count (3) and switch order on Settings -> Alerts stay unchanged. Effective
   state = master on AND category not explicitly false (an absent categories object means all
   categories on, which is what an older backend / fixture returns). */
function alertCategoryRowsHtml(on, cats) {
  const c = cats && typeof cats === "object" ? cats : {};
  let out = "";
  ALERT_CATEGORY_GROUPS.forEach((grp) => {
    const rows = ALERT_CATEGORY_ROWS.filter((r) => r.grp === grp);
    if (!rows.length) return;
    out += `<div class="don-label mt12">${esc(grp)}</div><div class="list">`;
    out += rows
      .map((r) => {
        const eff = on && c[r.k] !== false;
        return `<div class="lrow wrap" data-alert-cat="${esc(r.k)}">
      <div class="lr-ic neutral">${icon("bell")}</div>
      <div class="lr-main"><div class="lr-t">${esc(r.label)}</div><div class="lr-s">${esc(r.sub)}</div></div>
      <div class="lr-right"><button type="button" class="aswitch ${eff ? "on" : ""}" id="alertCat_${esc(r.k)}" role="switch" aria-checked="${eff}" aria-label="${esc(r.label)}" onclick="toggleAlertCategory('${esc(r.k)}')" ${on ? "" : "disabled"}></button></div>
    </div>`;
      })
      .join("");
    out += `</div>`;
  });
  return out;
}
function alertCategoryLabel(kind) {
  const r = ALERT_CATEGORY_ROWS.find((x) => x.k === kind);
  return r ? r.label : String(kind || "");
}
/* Blocked-banner actions: use the app bridge when present (requestNotifications asks Android 13+
   for POST_NOTIFICATIONS; openSecuritySettings opens the Android settings screen); a browser
   without the bridge gets an explanatory toast instead of a silent no-op. */
function alertsAllowNotifications() {
  if (nativeHas("requestNotifications")) {
    try {
      Z0Native.requestNotifications();
      return;
    } catch (e) {}
  }
  toast("Notification permission is requested inside the Android app", "info");
}
function alertsOpenAndroidSettings() {
  if (nativeHas("openSecuritySettings")) {
    try {
      Z0Native.openSecuritySettings();
      return;
    } catch (e) {}
  }
  toast("Notification settings are in Android system settings on the device", "info");
}
/* Wallet notifications card: #setAlerts master switch, #alertsBlocked when system notifications
   are denied (with Allow / Android settings buttons), the ten per-category switches, the
   lock-screen privacy note, deduplicated #alertsHistory and the private-by-default note. None of
   these switches use the legacy .switch class so the existing three dashboard alert toggles
   above stay the only .switch controls on this page. */
function walletAlertsCardHtml() {
  const al = alertsStatus();
  const on = al.notifications === true;
  const blocked = al.permission === "denied" || al.system_blocked === true;
  const hist = alertsHistoryDedup(al.history);
  const cats = al.categories && typeof al.categories === "object" ? al.categories : {};
  const onCount = ALERT_CATEGORY_ROWS.filter((r) => cats[r.k] !== false).length;
  const rows = hist.length
    ? hist
        .map((h) => `<div class="lrow"><div class="lr-ic neutral">${icon("bell")}</div><div class="lr-main"><div class="lr-t">${esc(h.title)}</div><div class="lr-s">${h.time != null ? esc(fmtDateTime(h.time)) : "time not reported"}</div></div></div>`)
        .join("")
    : `<div class="empty">${icon("bell")}<b>No wallet alerts yet</b><span>Deposits, mining and staking rewards, automatic staking proposals and bond results, and monitoring interruptions appear here.</span></div>`;
  const privNote = "Amounts, addresses and identifiers are hidden on the Android lock screen by default. A locked screen shows only generic text (\"Z0 wallet activity\" and a kind-only sentence); the kind and the amount appear only while the device is unlocked. Notifications never include private keys, view keys, passphrases or transaction secrets.";
  return `<div class="card mt16" id="alertsCard">
    <div class="card-h"><div class="card-ic violet">${icon("bell")}</div><h2>Wallet Notifications</h2><span class="sp"></span>${blocked ? "" : `<span class="chip ${on ? "ok" : "neutral"}" id="alertsStateChip">${on ? "On" : "Off"}</span>`}</div>
    <div class="lrow wrap">
      <div class="lr-ic neutral">${icon("bell")}</div>
      <div class="lr-main"><div class="lr-t">Wallet notifications</div><div class="lr-s">Private Android notifications for incoming payments, mining and staking rewards, automatic staking proposals and bond results, and monitoring interruptions or recovery. Off by default.</div></div>
      <div class="lr-right"><button type="button" class="aswitch ${on ? "on" : ""}" id="setAlerts" role="switch" aria-checked="${on}" aria-label="Wallet notifications" onclick="toggleWalletAlerts()"></button></div>
    </div>
    ${blocked ? `<div class="banner warn mt12" id="alertsBlocked" role="status">${icon("alert")}<div class="bn-body"><div>System notifications are blocked — alerts stay in the in-app history.</div><div class="rowf mt8"><button type="button" class="btn btn-soft btn-sm" id="alertsAllowBtn" onclick="alertsAllowNotifications()">Allow notifications</button><button type="button" class="btn btn-ghost btn-sm" id="alertsSettingsBtn" onclick="alertsOpenAndroidSettings()">Android settings</button></div></div></div>` : ""}
    <div class="mt12" id="alertsCategories"><div class="don-label">Notify me about${on ? " (" + onCount + " of " + ALERT_CATEGORY_ROWS.length + " on)" : ""}</div>
      ${on ? `<div class="note">Choose which wallet events raise an Android notification. Turning a category off stops its notifications only — the event still appears in the in-app history below, and notifications already skipped are never delivered later.</div>` : `<div class="note">Turn on Wallet notifications above to choose categories. Every category starts on; the switches below take effect once notifications are enabled.</div>`}
      ${alertCategoryRowsHtml(on, cats)}
    </div>
    <div class="note mt8" id="alertsPrivacyNote">${esc(privNote)}</div>
    <div class="mt12"><div class="don-label">In-app alert history${hist.length ? " (" + hist.length + ")" : ""}</div><div id="alertsHistory" class="list">${rows}</div></div>
  </div>`;
}
function toggleWalletAlerts() {
  return setWalletAlerts(!(alertsStatus().notifications === true));
}
async function setWalletAlerts(on) {
  on = !!on;
  const cur = alertsStatus().notifications === true;
  if (on === cur) return;
  if (on) {
    const ok = await reauth("Enable wallet notifications? Confirm your wallet passphrase. Alerts are generic and hide amounts, addresses and identifiers on the lock screen.");
    if (!ok) {
      toast("Wallet notifications not enabled — confirmation cancelled", "info");
      renderView(true);
      return;
    }
    try {
      if (nativeHas("requestNotifications")) Z0Native.requestNotifications();
    } catch (e) {}
    try {
      await withFresh(() => postJ("/api/alerts/settings", { notifications: true }), "Enable wallet notifications");
      toast("Wallet notifications enabled", "ok");
    } catch (e) {
      toastApiErr(e, "Could not enable wallet notifications");
    }
  } else {
    try {
      await postJ("/api/alerts/settings", { notifications: false });
      toast("Wallet notifications disabled", "ok");
    } catch (e) {
      toastApiErr(e, "Could not disable wallet notifications");
    }
  }
  try {
    await refreshStatus(true);
  } catch (e) {
    try {
      await refreshAuxStatus();
    } catch (e2) {}
    renderView(true);
  }
}
/* v3.2.0 Phase 2: flip one notification category. The server stores it through
   POST /api/alerts/settings {"categories":{"<kind>":bool}} (no fresh-auth window needed; the
   withFresh wrapper still re-prompts and retries once if the dashboard ever answers
   "reauth required"). The switch is inert while the master switch is off: it only shows a hint
   then. A failure re-renders from the unchanged server state so the switch never lies. */
async function toggleAlertCategory(kind) {
  const k = String(kind || "");
  const row = ALERT_CATEGORY_ROWS.find((r) => r.k === k);
  if (!row) return;
  const al = alertsStatus();
  if (al.notifications !== true) {
    toast("Turn on wallet notifications first", "info");
    return;
  }
  const cats = al.categories && typeof al.categories === "object" ? al.categories : {};
  const want = cats[k] === false; // currently off -> turn on; otherwise turn off
  try {
    await withFresh(() => postJ("/api/alerts/settings", { categories: { [k]: want } }), "Change wallet notification categories");
    toast((want ? "Notifications on: " : "Notifications off: ") + row.label, "ok");
  } catch (e) {
    toastApiErr(e, "Could not update wallet notification categories");
  }
  try {
    await refreshStatus(true);
  } catch (e) {
    try {
      await refreshAuxStatus();
    } catch (e2) {}
    renderView(true);
  }
}

/* ---- Storage Saver forecast contract section (#saverForecastV2) ----
   Contract values come from status.storage_saver.forecast.contract (preferred), then
   status.storage_saver.contract, then the /api/storage/forecast endpoint response. When none is
   present the section is not rendered (older backends keep the existing card unchanged). */
function fcContractOf(st) {
  const sources = [];
  if (st && typeof st === "object" && st.storage_saver && typeof st.storage_saver === "object") sources.push(st.storage_saver);
  if (S.status && S.status.storage_saver && typeof S.status.storage_saver === "object") sources.push(S.status.storage_saver);
  const looksLikeContract = (o) => !!o && typeof o === "object" && (o.measured_gb_day !== undefined || o.free_after_gb !== undefined || o.model_label !== undefined || o.projected_30d_gb !== undefined || o.days_to_eligibility !== undefined);
  for (const ss of sources) {
    const f = ss.forecast && typeof ss.forecast === "object" ? ss.forecast : null;
    if (f && f.contract && typeof f.contract === "object") return f.contract;
    if (ss.contract && typeof ss.contract === "object") return ss.contract;
    if (looksLikeContract(f)) return f;
  }
  const top = S.status && S.status.contract && typeof S.status.contract === "object" ? S.status.contract : null;
  if (looksLikeContract(top)) return top;
  const g = S.storageForecast;
  if (g && typeof g === "object") {
    if (g.contract && typeof g.contract === "object") return g.contract;
    const gf = g.forecast && typeof g.forecast === "object" ? g.forecast : null;
    if (gf && gf.contract && typeof gf.contract === "object") return gf.contract;
    if (looksLikeContract(gf)) return gf;
    if (looksLikeContract(g)) return g;
  }
  return null;
}
/* Two-decimal contract string ("6.63") or null; numbers are formatted to two decimals. */
function fcv2Fmt(v) {
  if (v == null || v === "") return null;
  if (typeof v === "number") return isFinite(v) ? v.toFixed(2) : null;
  const t = String(v).trim();
  if (!/^-?\d+(\.\d+)?$/.test(t)) return null;
  const n = Number(t);
  return isFinite(n) ? n.toFixed(2) : null;
}
function fcv2Int(v) {
  if (v == null || v === "") return null;
  const n = Number(v);
  return isFinite(n) ? Math.trunc(n) : null;
}
function fcv2Group(n) {
  return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}
function saverForecastV2Html(st) {
  const c = fcContractOf(st);
  if (!c) return "";
  const phase = c.phase != null && String(c.phase).trim() !== "" ? String(c.phase) : null;
  const measured = fcv2Fmt(c.measured_gb_day);
  const elig = fcv2Int(c.eligibility);
  const rem = fcv2Int(c.remaining_blocks);
  const days = fcv2Fmt(c.days_to_eligibility);
  const extra = fcv2Fmt(c.extra_gb);
  const freeAfter = fcv2Fmt(c.free_after_gb);
  const modelLabel = c.model_label != null && String(c.model_label).trim() !== "" ? String(c.model_label) : null;
  const projMb = fcv2Fmt(c.projected_mb_day);
  const proj30 = fcv2Fmt(c.projected_30d_gb);
  const reserveWarn = c.reserve_warning === true;
  const reclaimWarn = c.reclaim_warning === true;
  const logical = fcv2Fmt(c.logical_gb_day);
  const reserveHtml = reserveWarn ? `<div class="banner warn mt8" id="fcReserveWarn" role="status">${icon("alert")}<div class="bn-body">Reserve first: projected free space would fall below the stop reserve.</div></div>` : "";
  const reclaimHtml = reclaimWarn ? `<div class="banner bad mt8" id="fcReclaimWarn" role="status">${icon("alert")}<div class="bn-body">Reclamation not effective: allocated space is still rising after failed passes — eligibility is not reclamation.</div></div>` : "";
  const disp = (x) => (x == null ? "—" : x);
  // Measured (physical allocation) is shown once and never substituted by a model value.
  const measuredLine = measured != null ? measured + " GB/day" : "Insufficient samples";
  let logicalText = "—";
  if (logical != null) logicalText = logical + " GB/day";
  else if (S.status && S.status.storage && typeof saverGrowthLogical === "function") {
    try {
      const lg = saverGrowthLogical(S.status.storage);
      if (lg && lg.text) logicalText = String(lg.text);
    } catch (e) {}
  }
  const stg = S.status && S.status.storage && typeof S.status.storage === "object" ? S.status.storage : null;
  const reclaimTxt = c.reclaimed_gb != null && fcv2Fmt(c.reclaimed_gb) != null ? fcv2Fmt(c.reclaimed_gb) + " GB" : stg && stg.reclaimed_bytes != null ? fmtBytes(stg.reclaimed_bytes) : "—";
  const projectionLine = projMb != null ? projMb + " MB/day" : proj30 != null ? proj30 + " GB over 30 days" : "Insufficient samples";
  return `<section id="saverForecastV2" class="fcv2" aria-label="Storage forecast verification">
    <div class="don-label">Storage forecast — measured vs projected</div>
    <div class="fcv2-grid">
      <div class="fcv2-row" id="fcPhase">Phase: ${esc(disp(phase))}</div>
      <div class="fcv2-row" id="fcMeasured">Measured physical growth: ${esc(measured != null ? measured + " GB/day" : "—")}</div>
      <div class="fcv2-row" id="fcEligible">First eligible block: ${esc(elig != null ? fcv2Group(elig) : "—")}</div>
      <div class="fcv2-row" id="fcRemaining">Blocks to eligibility: ${esc(rem != null ? String(rem) : "—")}</div>
      <div class="fcv2-row" id="fcDays">Time to eligibility: ${esc(days != null ? days + " days" : "—")}</div>
      <div class="fcv2-row" id="fcExtra">Additional growth before eligibility: ${esc(extra != null ? extra + " GB" : "—")}</div>
      <div class="fcv2-row" id="fcFreeAfter">Free space after growth: ${esc(freeAfter != null ? freeAfter + " GB" : "—")}</div>
      <div class="fcv2-row" id="fcModel">Model: ${esc(disp(modelLabel))}</div>
      ${projMb != null ? `<div class="fcv2-row" id="fcProjMb">Projected rate: ${esc(projMb)} MB/day</div>` : ""}
      <div class="fcv2-row" id="fcProj30">30-day projection: ${esc(proj30 != null ? proj30 + " GB" : "—")}</div>
    </div>
    ${reserveHtml}${reclaimHtml}
    <div class="fcv2-lines">
      <div id="fcLineMeasured">Measured (physical allocation): ${esc(measuredLine)}</div>
      <div id="fcLineLogical">Logical growth (not physical): ${esc(logicalText)}</div>
      <div id="fcLineReclaim">Actual reclamation (reported/punched separate): ${esc(reclaimTxt)}${reclaimWarn ? " — not effective" : ""}</div>
      <div id="fcLineProjection">Projection (conditional model — not measured): ${esc(projectionLine)}</div>
    </div>
  </section>`;
}

/* ------------------------------------------------------------------------------------------------
   21. Alerts, polling, boot
   ------------------------------------------------------------------------------------------------ */
function checkAlerts(st) {
  const p = S.alertPrev;
  const cur = {
    running: !!(st.node && st.node.running),
    rpc: !!(st.node && st.node.rpc_ok),
    voter: !!(st.voter && st.voter.running),
    daemon: !!(st.wallet && st.wallet.daemon_running),
    low: !!(st.storage && st.storage.days_left != null && st.storage.days_left < 3),
    warnTier: (st.system && st.system.storage_est && st.system.storage_est.warn_tier) || "",
    lowStop: !!(st.system && st.system.storage_est && st.system.storage_est.low_storage_stop),
  };
  S.alertPrev = cur;
  if (!p || !S.prefs.alerts) return;
  const a = S.prefs.alerts;
  if (a.offline) {
    if (p.running && !cur.running) toast("Node stopped", "bad", 6000);
    else if (p.rpc && !cur.rpc) toast("Node RPC is not answering", "bad", 6000);
    if (p.voter && !cur.voter) toast("Voter is not running — finality votes cannot be cast", "bad", 6000);
  }
  if (a.daemon && p.daemon && !cur.daemon) toast("Staking daemon stopped — automatic attestations are off", "bad", 6000);
  if (a.storage) {
    if (cur.lowStop && !p.lowStop) toast("Low-storage stop: the node paused to protect data", "bad", 7000);
    else if (cur.warnTier && cur.warnTier !== p.warnTier) toast("Storage warning: " + cur.warnTier, "bad", 7000);
    else if (cur.low && !p.low) toast("Storage is low: under 3 days at the current growth rate", "bad", 7000);
  }
}
let pollTimer = null;
let pollWanted = false;
function startPolling() {
  pollWanted = true;
  if (pollTimer) return;
  pollTimer = setInterval(() => {
    if (document.hidden) return;
    refreshStatus(false);
    tickClock();
    quietRefresh();
  }, perfPollSecs() * 1000);
}
function stopPolling() {
  pollWanted = false;
  if (pollTimer) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
}
// Re-arm the status timer with the interval of the active performance profile (Phase 21).
function restartPolling() {
  if (!pollWanted) return;
  if (pollTimer) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
  pollTimer = setInterval(() => {
    if (document.hidden) return;
    refreshStatus(false);
    tickClock();
    quietRefresh();
  }, perfPollSecs() * 1000);
}
function quietRefresh() {
  const tab = S.tab;
  if (tab === "overview" || tab === "wallet" || tab === "staking" || tab === "rewards" || tab === "mining") {
    ensureWallet();
  }
  if (tab === "overview" || tab === "staking" || tab === "rewards") ensureNodeData();
  if (tab === "overview" || tab === "node" || tab === "system" || tab === "mining") ensureHistory();
}
function boot() {
  loadPrefs();
  applyTheme();
  const q = new URLSearchParams(location.search);
  if (GabaraLooks.valid(q.get("theme"))) {
    // Boot override (capture/test tooling): in memory only, never saved to the preferences cookie.
    S.prefs.theme = q.get("theme");
    applyTheme();
  }
  if (q.get("shot") === "1") document.documentElement.classList.add("no-anim");
  const hash = parseHash();
  if (hash && NAV.some((n) => n.id === hash.tab)) {
    S.tab = hash.tab;
    if (hash.sub) S.sub[S.tab] = hash.sub;
  } else if (q.get("tab") && NAV.some((n) => n.id === q.get("tab"))) {
    S.tab = q.get("tab");
    if (q.get("sub")) S.sub[S.tab] = q.get("sub");
  }
  $("app").classList.toggle("collapsed", !!S.prefs.collapsed);
  renderNav();
  renderTopbar();
  renderSideFoot();
  document.addEventListener("click", (e) => {
    try {
      if (!e.target.closest("[data-menu]")) closeMenus();
    } catch (err) {}
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Tab") {
      // Keep keyboard focus inside an open dialog (focus trap): Tab from the last focusable
      // control wraps to the first, Shift+Tab from the first wraps to the last.
      try {
        const o = $("overlay");
        const md = o && overlayKind === "dialog" ? o.querySelector(".modal") : null;
        if (md) {
          // HTML controls only (an SVG <use href> is not focusable and must not become the wrap target).
          const f = Array.from(md.querySelectorAll('button, input, select, textarea, a[href], [tabindex]:not([tabindex="-1"])')).filter((el) => !el.disabled && el.namespaceURI === "http://www.w3.org/1999/xhtml" && el.getClientRects().length > 0);
          if (f.length) {
            const first = f[0], last = f[f.length - 1], ae = document.activeElement;
            if (e.shiftKey) {
              if (ae === first || !md.contains(ae)) {
                e.preventDefault();
                last.focus();
              }
            } else if (ae === last || !md.contains(ae)) {
              e.preventDefault();
              first.focus();
            }
          }
        }
      } catch (err) {}
    }
    if (e.key === "Escape") {
      if (S.wizard.open) return;
      closeOverlay();
      closeMenus();
    }
  });
  window.addEventListener("hashchange", () => {
    const r = parseHash();
    if (r && r.tab && NAV.some((n) => n.id === r.tab) && (r.tab !== S.tab || (r.sub && r.sub !== S.sub[r.tab]))) {
      S.tab = r.tab;
      if (r.sub) S.sub[r.tab] = r.sub;
      renderNav();
      renderView(true);
      loadTabData(S.tab);
    }
  });
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      // The ornament closes itself on backgrounding; mirror it and do not reopen from stale state.
      walletEyeSuspended = true;
      stopPolling();
      syncWalletEye();
    } else {
      // Refresh the authoritative spending state before reopening the eye.
      walletEyeSuspended = true;
      startPolling();
      Promise.resolve(refreshStatus(true)).finally(() => {
        if (document.hidden) return;
        walletEyeSuspended = false;
        syncWalletEye({ force: true });
      });
      quietRefresh();
    }
  });
  startPolling();
  opStartLoop();
  refreshStatus(true).then(() => {
    loadTabData(S.tab);
    restoreActiveOp();
    if (window.Z0_TEST_HOOK && typeof window.Z0_TEST_HOOK === "function") {
      try {
        window.Z0_TEST_HOOK();
      } catch (e) {}
    }
  });
  // onboarding wizard for a fresh install (skippable, shown once until finished or skipped)
  let wizardTimer = setInterval(() => {
    if (!S.status) return;
    clearInterval(wizardTimer);
    const onb = S.status.onboarding;
    // rc11: remember completed setup (server run/onboarding.json or the local completion cookie).
    if (!(onb && onb.done) && !wizardLocallyDone() && !S.wizard.open && !S.wizard.dismissed) startWizard(false);
  }, 700);
  window.__z0 = {
    S,
    openTab,
    openSub,
    renderView,
    refreshStatus,
    openSend,
    openReceive,
    openAddressModal,
    openTxDetail,
    openAddressBook,
    openStakeModal,
    openManageBonds,
    openRecoverModal,
    openUnlockModal,
    startWizard,
    loadLogs,
    ensureWallet,
    ensureBonds,
    ensureNodeData,
    ensureHistory,
    paintCharts,
    opRenderAll,
    opRenderDock,
    opStartLoop,
    opTick,
    pollOpNow,
    opAdopt,
    opFinish,
    refreshWalletNow,
    requireUnlockedFor,
    restoreActiveOp,
    refreshWalletIdle,
    syncWalletEye,
    walletEyeState,
    walletEyeStateFor,
    walletEyeDebug,
    stopPolling,
    startPolling,
    // v3.2.0: snapshot, automatic staking and notification helpers (read-only accessors).
    balanceSnapshot,
    fmtAtomsZ0,
    openAutoStakeModal,
    refreshAuxStatus,
    // v3.2.0 Phase 3: unresolved-intent recovery helpers (reconcile / dismiss with verified evidence).
    reconcileAutoStake,
    dismissAutoStake,
    autoStateKey,
    autoUnresolvedInfo,
    // v3.2.0 Phase 1: read-only live-balance scanner status / extras helpers.
    watchScannerStatusNow,
    get watchStatus() {
      return watchStatus();
    },
    get autoStake() {
      return autoStatus();
    },
    get alertsStatus() {
      return alertsStatus();
    },
  };
  // clock tick every 15 s (keeps the topbar clock fresh without re-rendering)
  setInterval(() => {
    if (!document.hidden) tickClock();
  }, 15000);
}
if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
else boot();

/*__CHUNK7__*/
