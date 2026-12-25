(function(){function e(e){let t=0,n=0,{width:r,height:i,pixels:a}=e,o=Math.max(1,Math.floor(Math.min(r,i)/16));for(let e=Math.floor(i*.2);e<i*.8;e+=o)for(let i=Math.floor(r*.1);i<r*.9;i+=o){let o=(e*r+i)*4;t+=a[o]*.299+a[o+1]*.587+a[o+2]*.114,n+=1}return n?t/n/255:0}var t=class e{gl;program;at=new Map;texture;area=[0,0,1,1];texelsPerPx=1;hasScene=!1;static create(t){let n=t.getContext(`webgl2`,{alpha:!0,premultipliedAlpha:!0,antialias:!1,depth:!1,powerPreference:`low-power`});if(!n)return null;try{return new e(n)}catch(e){return console.warn(`Glass effect is not available`,e),null}}constructor(e){this.gl=e;let t=e.createProgram();for(let[n,r]of[[e.VERTEX_SHADER,`#version 300 es
in vec2 corner;
void main() { gl_Position = vec4(corner, 0.0, 1.0); }`],[e.FRAGMENT_SHADER,`#version 300 es
precision highp float;
uniform vec2 size;
uniform float dpr;
uniform vec4 body;      // center x, y, half width, half height
uniform vec2 drop;      // center x, radius
uniform sampler2D scene;
uniform vec4 area;      // x, y, width, height of the texture
uniform float hasScene;
uniform float texelsPerPx;
uniform float dark, calm, voice, think, time, accentAmount;
uniform vec3 accent;
uniform vec2 light;
out vec4 color;

float shape(vec2 p) {
  vec2 q = p - body.xy;
  // The voice makes the surface tremble like water in a glass.
  float wave = voice * sin(q.x * 0.055 - time * 5.0) * sign(q.y) * smoothstep(0.0, body.w, abs(q.y));
  float r = body.w;
  float straight = max(body.z - r, 0.0);
  float d = length(vec2(max(abs(q.x) - straight, 0.0), q.y)) - r - wave * 0.7 - voice * 0.5;
  if (drop.y > 0.3) {
    float e = length(p - vec2(drop.x, body.y)) - drop.y;
    float k = 9.0;
    float h = max(k - abs(d - e), 0.0) / k;
    d = min(d, e) - h * h * k * 0.25;
  }
  return d;
}

vec3 behind(vec2 p, float blur) {
  vec2 uv = clamp((p - area.xy) / area.zw, 0.002, 0.998);
  float radius = blur * texelsPerPx;
  float level = max(log2(max(radius, 1.0)) - 0.6, 0.0);
  vec2 texel = blur / area.zw;
  vec3 sum = textureLod(scene, uv, level).rgb * 2.0;
  float weight = 2.0;
  for (int i = 0; i < 14; i++) {
    float a = float(i) * 2.399963;
    float r = sqrt((float(i) + 0.5) / 14.0);
    float w = 1.0 - r * 0.45;
    sum += textureLod(scene, clamp(uv + vec2(cos(a), sin(a)) * r * texel, 0.002, 0.998), level).rgb * w;
    weight += w;
  }
  return sum / weight;
}

void main() {
  vec2 p = vec2(gl_FragCoord.x, size.y * dpr - gl_FragCoord.y) / dpr;
  float d = shape(p);
  float inside = clamp(0.5 - d * dpr, 0.0, 1.0);

  // A faint contact shadow, so that the glass does not float on a white page.
  float below = shape(p - vec2(0.0, 1.6));
  float shadow = (1.0 - inside) * 0.24 * exp(-max(below, 0.0) * 0.34) * smoothstep(0.0, 5.0, body.w);
  if (inside <= 0.0) {
    color = vec4(0.0, 0.0, 0.0, shadow);
    return;
  }

  const vec2 e = vec2(0.6, 0.0);
  vec2 n = vec2(shape(p + e.xy) - shape(p - e.xy), shape(p + e.yx) - shape(p - e.yx));
  n = length(n) > 0.0001 ? normalize(n) : vec2(0.0, -1.0);

  // The edge of the glass is round, the middle is flat.
  float bevel = clamp(body.w * 0.82, 3.0, 15.0);
  float depth = clamp(-d / bevel, 0.0, 1.0);
  float slope = pow(1.0 - depth, 2.4);

  // While thinking, a soft bulge wanders from end to end.
  float at = body.x + sin(time * 2.6) * max(body.z - body.w * 0.7, 0.0);
  vec2 toLens = (p - vec2(at, body.y)) / max(body.w * 0.95, 1.0);
  float lens = think * exp(-dot(toLens, toLens) * 1.7);

  vec3 glass;
  float alpha = 1.0;
  if (hasScene > 0.5) {
    vec2 bend = -n * slope * bevel * 1.55 - toLens * body.w * lens * 0.5;
    float blur = mix(mix(4.2, 8.0, calm), 0.5, smoothstep(0.02, 0.5, slope));
    // Glass bends blue light a little more than red light.
    vec3 mid = behind(p + bend, blur);
    float red = behind(p + bend * 0.93, blur).r;
    float blue = behind(p + bend * 1.07, blur).b;
    glass = vec3(red, mid.g, blue);
    float grey = dot(glass, vec3(0.299, 0.587, 0.114));
    glass = clamp(mix(vec3(grey), glass, 1.28), 0.0, 1.0);
    // Evens out the backdrop just enough for the text; the rim stays clear.
    float cover = mix(mix(0.44, 0.74, calm), 0.18, slope);
    vec3 darkGlass = glass * (1.0 - cover) + vec3(0.018, 0.02, 0.026);
    vec3 lightGlass = 1.0 - (1.0 - glass) * (1.0 - cover);
    glass = mix(lightGlass, darkGlass, dark);
  } else {
    glass = mix(vec3(0.95), vec3(0.075, 0.08, 0.095), dark);
    glass += (0.10 - 0.15 * (p.y - body.y + body.w) / max(2.0 * body.w, 1.0)) * mix(0.3, 1.0, dark);
    alpha = mix(mix(0.80, 0.92, calm), 0.52, slope * 0.8);
  }

  glass = mix(glass, accent, accentAmount * (0.10 + 0.38 * slope));

  // Light: a thin bright line on the side of the light, a weaker one opposite, and a soft glow
  // inside where the light leaves the glass.
  float facing = dot(n, light);
  float line = exp(-pow((d + 0.75) / 0.62, 2.0));
  float shine = pow(max(facing, 0.0), 2.2) + 0.55 * pow(max(-facing, 0.0), 3.0);
  float glow = exp(-pow((depth - 0.38) / 0.26, 2.0)) * max(-facing, 0.0);
  glass *= 1.0 - mix(0.20, 0.34, dark) * slope * max(-facing, 0.0) * (1.0 - line);
  // On light glass a white line alone is invisible, so a fine dark one sits just outside it.
  float edge = exp(-pow((d + 0.1) / 0.55, 2.0));
  glass *= 1.0 - edge * mix(0.42, 0.10, dark);
  float bright = line * (0.16 + (0.86 + 0.25 * voice) * shine) + glow * mix(0.16, 0.10, dark) + lens * 0.15;
  glass += (1.0 - glass) * clamp(bright, 0.0, 1.0);
  alpha = max(alpha, clamp(line * shine + 0.35 * line, 0.0, 0.95));

  float a = alpha * inside;
  color = vec4(clamp(glass, 0.0, 1.0) * a, a + shadow * (1.0 - a));
}`]]){let i=e.createShader(n);if(e.shaderSource(i,r),e.compileShader(i),!e.getShaderParameter(i,e.COMPILE_STATUS)&&!e.isContextLost())throw Error(e.getShaderInfoLog(i)??`shader`);e.attachShader(t,i)}if(e.linkProgram(t),!e.getProgramParameter(t,e.LINK_STATUS))throw Error(e.getProgramInfoLog(t)??`program`);this.program=t,e.useProgram(t),e.bindBuffer(e.ARRAY_BUFFER,e.createBuffer()),e.bufferData(e.ARRAY_BUFFER,new Float32Array([-1,-1,3,-1,-1,3]),e.STATIC_DRAW);let n=e.getAttribLocation(t,`corner`);e.enableVertexAttribArray(n),e.vertexAttribPointer(n,2,e.FLOAT,!1,0,0),this.texture=e.createTexture(),e.bindTexture(e.TEXTURE_2D,this.texture),e.texParameteri(e.TEXTURE_2D,e.TEXTURE_WRAP_S,e.CLAMP_TO_EDGE),e.texParameteri(e.TEXTURE_2D,e.TEXTURE_WRAP_T,e.CLAMP_TO_EDGE),e.texParameteri(e.TEXTURE_2D,e.TEXTURE_MIN_FILTER,e.LINEAR_MIPMAP_LINEAR),e.texImage2D(e.TEXTURE_2D,0,e.RGBA,1,1,0,e.RGBA,e.UNSIGNED_BYTE,new Uint8Array(4)),e.generateMipmap(e.TEXTURE_2D)}setBackdrop(e){if(this.hasScene=e!==null,!e)return;let t=this.gl;t.texImage2D(t.TEXTURE_2D,0,t.RGBA,e.width,e.height,0,t.RGBA,t.UNSIGNED_BYTE,e.pixels),t.generateMipmap(t.TEXTURE_2D),this.area=[e.rect.x,e.rect.y,e.rect.width,e.rect.height],this.texelsPerPx=e.width/e.rect.width}loc(e){return this.at.has(e)||this.at.set(e,this.gl.getUniformLocation(this.program,e)),this.at.get(e)}draw(e,t,n,r,i){let a=this.gl,o=a.canvas,s=Math.round(e*n),c=Math.round(t*n);(o.width!==s||o.height!==c)&&(o.width=s,o.height=c),a.viewport(0,0,s,c),a.uniform2f(this.loc(`size`),c>0?s/n:1,c/n),a.uniform1f(this.loc(`dpr`),n),a.uniform4f(this.loc(`body`),r.x,r.y,r.halfW,r.halfH),a.uniform2f(this.loc(`drop`),r.dropX,r.dropR),a.uniform4f(this.loc(`area`),...this.area),a.uniform1f(this.loc(`texelsPerPx`),this.texelsPerPx),a.uniform1f(this.loc(`hasScene`),+!!this.hasScene),a.uniform1f(this.loc(`dark`),i.dark),a.uniform1f(this.loc(`calm`),i.calm),a.uniform1f(this.loc(`voice`),i.voice),a.uniform1f(this.loc(`think`),i.think),a.uniform1f(this.loc(`time`),i.time),a.uniform1f(this.loc(`accentAmount`),i.accentAmount),a.uniform3f(this.loc(`accent`),...i.accent),a.uniform2f(this.loc(`light`),Math.cos(i.light),Math.sin(i.light)),a.clearColor(0,0,0,0),a.clear(a.COLOR_BUFFER_BIT),a.drawArrays(a.TRIANGLES,0,3)}},n=(e,t,n,r=13,i=19)=>{e.fillStyle=t,e.font=`${r}px "Noto Sans Bengali", "Segoe UI", sans-serif`,n.forEach((t,n)=>e.fillText(t,14,18+n*i))},r=[{name:`White document`,paint:(e,t,r)=>{e.fillStyle=`#fff`,e.fillRect(0,0,t,r),n(e,`#1c1c1e`,[`আজকের meeting-এ আমরা নতুন design নিয়ে কথা বলেছি, আর`,`the client wants the first draft before Sunday evening so`,`we need to finish the colour grade and send it for review`,`কাল সকালে অফিসে গিয়ে বাকি কাজগুলো শেষ করব ইনশাআল্লাহ`,`Please keep the old version until everyone has agreed.`,`তারপর আমরা একসাথে বসে সবকিছু আবার দেখে নেব, ঠিক আছে?`])}},{name:`Code editor`,paint:(e,t,n)=>{e.fillStyle=`#1e1f26`,e.fillRect(0,0,t,n),e.font=`13px Consolas, monospace`;let r=[`const`,`frame`,`=`,`await`,`source(rect)`,`if`,`(!frame)`,`return`,`null;`],i=[`#c792ea`,`#82aaff`,`#89ddff`,`#c792ea`,`#ffcb6b`,`#f78c6c`,`#c3e88d`,`#ff5370`];for(let t=0;t<8;t+=1){let n=12+t%3*18;for(let a=0;a<6;a+=1){let o=r[(t*5+a)%r.length];e.fillStyle=i[(t*3+a)%i.length],e.fillText(o,n,16+t*18),n+=e.measureText(o).width+8}}}},{name:`Evening landscape`,paint:(e,t,n)=>{let r=e.createLinearGradient(0,0,0,n);r.addColorStop(0,`#2b3a7a`),r.addColorStop(.45,`#e0719a`),r.addColorStop(.7,`#ffb25e`),e.fillStyle=r,e.fillRect(0,0,t,n),e.fillStyle=`#ffe9b8`,e.beginPath(),e.arc(t*.6,n*.52,20,0,7),e.fill();for(let[r,i]of[[.72,`#6b3a66`],[.84,`#2c1d3f`]]){e.fillStyle=i,e.beginPath(),e.moveTo(0,n);for(let i=0;i<=t;i+=6)e.lineTo(i,n*(r-.09*Math.sin(i*.03+r*20)));e.lineTo(t,n),e.fill()}}},{name:`Colour blocks`,paint:(e,t,n)=>{let r=[`#ff3b30`,`#ff9500`,`#ffcc00`,`#34c759`,`#00c7be`,`#007aff`,`#5856d6`,`#af52de`];for(let i=0;i<t;i+=30)for(let t=0;t<n;t+=30)e.fillStyle=r[(i/30+t/30*3)%r.length],e.fillRect(i,t,30,30)}},{name:`Hard contrast`,paint:(e,t,n)=>{for(let r=0;r<t;r+=16)for(let t=0;t<n;t+=16)e.fillStyle=(r/16+t/16)%2?`#000`:`#fff`,e.fillRect(r,t,16,16)}},{name:`Medium grey`,paint:(e,t,r)=>{e.fillStyle=`#808080`,e.fillRect(0,0,t,r),n(e,`#d5d5d5`,[`Settings`,`Colour management`,`Output blanking`,`Proxy media`,`Audio`,`Export`])}},{name:`Black`,paint:(e,t,n)=>{e.fillStyle=`#000`,e.fillRect(0,0,t,n)}},{name:`Moving video`,moving:!0,paint:(e,t,n,r)=>{e.fillStyle=`#10261f`,e.fillRect(0,0,t,n);for(let i=0;i<9;i+=1){let a=t*(.5+.48*Math.sin(r*(.3+i*.05)+i*2.1)),o=n*(.5+.45*Math.cos(r*(.4+i*.03)+i)),s=e.createRadialGradient(a,o,2,a,o,46);s.addColorStop(0,`hsl(${i*47%360} 85% 62%)`),s.addColorStop(1,`transparent`),e.fillStyle=s,e.fillRect(0,0,t,n)}}}],i={inserted:[.2,.84,.45],copied:[.2,.84,.45],silent:[1,.66,.15],translate:[.26,.55,1]},a=48,o=document.getElementById(`pill-stage`);o&&function(n){let o=n.querySelector(`.demo-scene`),s=n.querySelector(`.demo-glass`),c=n.querySelector(`.demo-pill`),l=n.querySelector(`.demo-drop`),u=[...c.querySelectorAll(`.demo-bars i`)],d=o.getContext(`2d`,{willReadFrequently:!0}),f=t.create(s);if(!d||!f)return;n.classList.add(`is-live`),document.querySelectorAll(`[data-demo-controls]`).forEach(e=>e.hidden=!1);let p=window.matchMedia(`(prefers-reduced-motion: reduce)`),m=`listening`,h=r.find(e=>e.name===`Evening landscape`)??r[0],g=!0,_=!0,v=!1,y=0,b=0,x=0,S={x:.5,y:.5},C={now:120,speed:0},w={dark:1,calm:.18,think:0,accent:0,drop:0},T=[1,1,1],E=t=>{if(!v)return;window.requestAnimationFrame(E);let r=Math.min(.034,y?(t-y)/1e3:.016);y=t,b+=r*(p.matches?.3:1);let s=n.clientWidth,D=n.clientHeight,O=Math.min(window.devicePixelRatio||1,2);if(g||h.moving||o.width!==Math.round(s*O)){o.width=Math.round(s*O),o.height=Math.round(D*O);let e=Math.max(1,s/480);d.setTransform(O*e,0,0,O*e,0,0),h.paint(d,s/e,D/e,b),g=!0}let k=c.offsetWidth;C.speed+=((k-C.now)*250-C.speed*(p.matches?41:19))*r,C.now+=C.speed*r;let A={x:Math.max(0,s-k-72),y:Math.max(0,D-a-24)},j=36+k/2+A.x*S.x,M=36+A.y*S.y;c.style.transform=`translate(${j-k/2}px, ${M-a/2}px)`;let N=m===`listening`||m===`translate`?.25+.55*Math.max(0,Math.sin(b*5.2)*Math.sin(b*1.7+1)):0;x+=(N-x)*Math.min(1,r*14),u.forEach((e,t)=>{let n=1-Math.abs(t-5)/5,r=x*(.45+.65*n)*(.75+.35*Math.sin(b*9+t*1.7));e.style.height=`${Math.max(4,Math.min(28,r*34))}px`});let P=(e,t,n)=>e+(t-e)*(1-Math.exp(-r*n)),F=m===`copied`||m===`silent`;w.dark=P(w.dark,+!!_,9),w.calm=P(w.calm,F?1:.18,12),w.think=P(w.think,+(m===`thinking`),8),w.accent=P(w.accent,+!!i[m],10),w.drop=P(w.drop,+(m===`translate`),12),T=i[m]??T;let I=j-k/2-7-a/2;l.style.transform=`translate(${I-a/2}px, ${M-a/2}px)`,l.style.opacity=String(w.drop);let L=Math.max(-.13,Math.min(.13,C.speed*42e-5)),R={x:j,y:M,halfW:Math.max(8,C.now/2),halfH:a/2*(1-L),dropX:I+(1-w.drop)*40,dropR:a/2*w.drop},z={dark:w.dark,calm:w.calm,voice:p.matches?0:x,think:w.think,accent:T,accentAmount:w.accent,time:b,light:-2.15+x*.5},B=Math.max(0,Math.floor(I-a/2-14)),V=Math.max(0,Math.floor(M-a/2-14)),H={x:B,y:V,width:Math.min(s,Math.ceil(j+k/2+14))-B,height:Math.min(D,Math.ceil(M+a/2+14))-V};if(g){let t=d.getImageData(H.x*O,H.y*O,H.width*O,H.height*O),r={width:t.width,height:t.height,pixels:new Uint8Array(t.data.buffer),rect:H};f.setBackdrop(r);let i=e(r);_=_?i<.6:i<.45,n.classList.toggle(`on-light`,!_),g=!1}f.draw(s,D,O,R,z)};new IntersectionObserver(([e])=>{let t=v;(v=e.isIntersecting)&&!t&&(y=0,g=!0,window.requestAnimationFrame(E))}).observe(n),new ResizeObserver(()=>g=!0).observe(n),document.fonts?.ready.then(()=>g=!0);let D=(e,t)=>{let n=document.querySelectorAll(`[data-demo-${e}]`);n.forEach(r=>r.addEventListener(`click`,()=>{n.forEach(e=>e.setAttribute(`aria-pressed`,String(e===r))),t(r.getAttribute(`data-demo-${e}`)),g=!0}))};D(`state`,e=>{m=e,c.dataset.state=m===`translate`?`listening`:m}),D(`scene`,e=>h=r.find(t=>t.name===e)??h);let O=(e,t)=>{S.x=Math.max(0,Math.min(1,e)),S.y=Math.max(0,Math.min(1,t)),c.setAttribute(`aria-valuenow`,String(Math.round(S.x*100))),g=!0},k=null;c.addEventListener(`pointerdown`,e=>{c.setPointerCapture(e.pointerId),k={x:e.clientX,y:e.clientY,from:{...S}}}),c.addEventListener(`pointermove`,e=>{if(!k)return;let t=Math.max(1,n.clientWidth-c.offsetWidth-72),r=Math.max(1,n.clientHeight-a-24);O(k.from.x+(e.clientX-k.x)/t,k.from.y+(e.clientY-k.y)/r)});for(let e of[`pointerup`,`pointercancel`])c.addEventListener(e,()=>k=null);c.addEventListener(`keydown`,e=>{let t={ArrowLeft:[-.06,0],ArrowRight:[.06,0],ArrowUp:[0,-.15],ArrowDown:[0,.15]}[e.key];t&&(e.preventDefault(),O(S.x+t[0],S.y+t[1]))}),s.addEventListener(`webglcontextlost`,()=>{v=!1,n.classList.remove(`is-live`)})}(o)})();