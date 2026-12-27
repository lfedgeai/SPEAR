/* One coordinate system for regions, neighborhoods and components.
   所有层级共用世界坐标；缩放不改变组件的地理位置。 */
(() => {
  const en = document.documentElement.lang === 'en', tr = (zh, us) => en ? us : zh
  const $ = id => document.getElementById(id), map = $('map'), world = $('world')
  const NS = 'http://www.w3.org/2000/svg', W = 1440, H = 1010
  Object.assign(atlasCatalog, atlasExtra)
  atlasLinks.push(...atlasExtraLinks)
  const svg = (tag, attrs, parent, text) => {
    const e = document.createElementNS(NS, tag)
    for (const [k,v] of Object.entries(attrs)) e.setAttribute(k,v)
    if (text != null) e.textContent = text
    parent.append(e); return e
  }
  const html = (tag, text, cls) => {
    const e = document.createElement(tag); e.textContent = text
    if (cls) e.className = cls
    return e
  }
  const layered = document.documentElement.dataset.view === 'layers'
  const systemRegions = [
    ['web',tr('浏览器','Browser clients'),'WEB','#396c92','#e4eff6',18,68,218,620,1],
    ['smsRegion','SMS',tr('控制面','CONTROL PLANE'),'#147559','#e1efe1',268,68,552,620,2],
    ['nodeRegion','Spearlet',tr('执行节点','EXECUTION NODE'),'#765290','#eee7f4',852,68,570,620,2],
    ['infra',tr('公共契约与基础设施','Contracts & infrastructure'),'INFRA','#9a692c','#f6eddc',268,730,1154,259,4],
  ]
  const systemDistricts = [
    ['web','clients','应用','Applications','admin console'],['web','sharedUi','共享控件','Shared UI','ui'],
    ['web','adminPages','业务管理页面','Management pages','projectPage projectTree projectStorage backendPage credPage'],
    ['smsRegion','smsEntry','入口与装配','Entry & composition','sms grpc service adminhttp'],
    ['smsRegion','access','网关与会话','Gateway & sessions','gateway admission trigger session stream'],
    ['smsRegion','tasks','Task 写入','Task mutations','domain register life registry repo tracker'],
    ['smsRegion','projectDomain','Project · 项目层次','Projects & hierarchy','projectAdmin projectRpc projects'],
    ['smsRegion','filesys','项目文件系统','Project filesystem','fsAdmin pfs fsrepo fshandle fscontent'],
    ['smsRegion','objects','对象与引用','Objects & references','blobs objmeta consumers'],
    ['smsRegion','ops','索引与维护','Indexes & maintenance','index maintenance mail'],
    ['smsRegion','backendDomain','AI Backends · 后端控制面','AI backends & placement','aiadmin controlRpc backendService placementService statusService backendRepo modelViews'],
    ['smsRegion','credentialDomain','Credentials · 凭证管理','Credential management','credAdmin credState cipher'],
    ['smsRegion','catalogs','MCP 目录与后端快照','MCP catalog & backend reports','catalogState catalogRepo reportState'],
    ['nodeRegion','nodeEntry','入口与控制器','Entry & controllers','node localgrpc shared controllers regnode'],
    ['nodeRegion','syncing','对账与同步','Reconciliation','sync assign mcpwatch'],
    ['nodeRegion','exec','执行与收尾','Execution & completion','function manager invocation workers dispatch state inbox'],
    ['nodeRegion','instances','实例与运行时','Instances & runtimes','replicas start runtime process kube wasm wasmi wasmedge'],
    ['nodeRegion','hostArea','宿主能力','Host capabilities','host scope fd files core'],
    ['nodeRegion','models','AI 与工具调用','AI & tool calls','chat ai airouter'],
    ['nodeRegion','nodeBackends','AI 后端装配与上报','Backend assembly & reports','backend assembly dynBackends reporter llama vllm'],
    ['nodeRegion','nodeCredentials','凭证同步与解析','Credential sync & resolution','creds credStore resolver'],
    ['infra','storage','存储原语','Storage primitives','kv content'],
    ['infra','net','网络生命周期','Network lifecycle','listeners'],
    ...atlasDistricts,
  ]
  const layout = layered ? responsibilityMap(tr,systemDistricts,atlasLinks) : null
  const regions = layout?.regions ?? systemRegions, districts = layout?.districts ?? systemDistricts
  const owners = new Map(systemDistricts.flatMap(([r,,,,items])=>items.split(' ').map(id=>[id,r])))
  const index = new Map(), regionIds=[], districtIds=[], componentIds=[]
  function put(id, type, name, x,y,w,h, extra) {
    if(index.has(id))throw new Error('Duplicate atlas coordinate ID: '+id)
    const o={id,type,name,x,y,w,h,cx:x+w/2,cy:y+h/2,...extra};index.set(id,o);return o
  }
  for (const [r,name,sub,color,fill,x,y,w,h,cols] of regions) {
    const region=put(r,0,name,x,y,w,h,{sub,color,fill,r});regionIds.push(r)
    const ds=districts.filter(d=>d[0]===r), rows=Math.ceil(ds.length/cols), dx=(w-12)/cols,dy=(h-27)/rows
    ds.forEach(([,id,zh,us,items],i)=>{
      const d=put(id,1,tr(zh,us),x+8+(i%cols)*dx,y+22+Math.floor(i/cols)*dy,dx-6,dy-6,{r,color,fill,items:items.split(' ')})
      districtIds.push(id)
      const columns=d.items.length>3?2:1, rowCount=Math.ceil(d.items.length/columns)
      const stepX=(d.w-8)/columns, stepY=(d.h-16)/rowCount
      d.items.forEach((n,j)=>{
        const c=atlasCatalog[n],cw=Math.min(stepX-5,125),ch=Math.min(stepY-4,15)
        const cx=d.x+4+(j%columns+.5)*stepX,cy=d.y+14+(Math.floor(j/columns)+.5)*stepY
        put(n,2,c[0],cx-cw/2,cy-ch/2,cw,ch,{r,d:id,color,fill,path:c[1],desc:c[en?3:2]})
        componentIds.push(n)
      })
    })
    region.count=componentIds.filter(n=>index.get(n).r===r).length
  }
  const kinds={call:[tr('调用','Call'),'#546f80'],rpc:[tr('跨接口','Transport'),'#007d83'],own:[tr('持有','Owns'),'#866099'],io:[tr('存储','I/O'),'#a16a27']}
  for(const [kind,[name,color]] of Object.entries(kinds)){
    const m=svg('marker',{id:'arrow-'+kind,viewBox:'0 0 8 8',refX:7,refY:4,markerWidth:6,markerHeight:6,orient:'auto'},$('defs'))
    svg('path',{d:'M0,0 L8,4 L0,8 Z',fill:color},m)
    const s=html('span',''),i=html('i','');i.style.borderColor=color;if(kind==='own')i.style.borderTopStyle='dashed';s.append(i,name);$('legend').append(s)
  }
  $('legend').append(html('span',tr('箭头：使用方 → 被使用方 · 精选源码关系','Arrows: user → dependency · selected source relationships'),'keynote'))
  const summary=layout?.summary ?? [
    ['web','smsRegion','rpc',tr('HTTP / WebSocket','HTTP / WebSocket')],
    ['smsRegion','nodeRegion','rpc',tr('提交执行','Invoke')],
    ['nodeRegion','smsRegion','rpc',tr('注册与对账','Register / reconcile')],
    ['smsRegion','infra','io',tr('元数据与正文','Metadata & content')],
    ['nodeRegion','infra','own',tr('监听生命周期','Listener ownership')]
  ]
  const home=()=>({x:W/2,y:H/2,z:1}), camera=home()
  let width,height,base,level=-1,selection=null,anim=0,paint=0
  const scale=()=>base*camera.z
  function project(x,y){return [(x-camera.x)*scale()+width/2,(y-camera.y)*scale()+height/2]}
  function unproject(x,y){return [(x-width/2)/scale()+camera.x,(y-height/2)/scale()+camera.y]}
  function resize(){width=map.clientWidth;height=map.clientHeight;base=Math.min(width/(W+20),height/(H+60));update()}
  const labels=[layered?tr('纵向职责概览','Responsibility layers'):tr('系统概览','System regions'),tr('职责子域','Subsystems'),tr('源码组件','Components'),tr('行为与源码入口','Behaviors & entries')]
  const presets=[1,2.2,4.6,7.1],picker=$('layer-picker')
  labels.forEach((text,i)=>picker.add(new Option(`${i+1} · ${text}`,String(i))))
  const layer=()=>camera.z<1.65?0:camera.z<3.45?1:camera.z<6.8?2:3
  picker.onchange=()=>{
    const i=Number(picker.value)
    if(i===0)return reset()
    // With no selection, open the closest documented behavior instead of empty space.
    // 未选组件时，第四层定位到最接近视野中心的行为，避免进入空白区域。
    let target=index.get(selection)
    if(i===3&&!target){
      const distance=n=>Math.hypot(n.cx-camera.x,n.cy-camera.y)
      target=Object.keys(atlasBehaviors).map(id=>index.get(id)).sort((a,b)=>distance(a)-distance(b))[0]
    }
    zoomTarget=target?.id||null
    fly(target?.cx??camera.x,target?.cy??camera.y,presets[i])
  }
  function ancestor(id,l){const n=index.get(id);return l===0?n.r:l===1?(n.d||id):id}
  function focus(id,inspect=true) {
    const n=index.get(id);if(!n)return
    const z=presets[n.type+1]
    if(inspect && n.type===2){selection=id;showInfo(n)}else clearInfo()
    fly(n.cx,n.cy,z)
  }
  function fly(x,y,z){
    cancelAnimationFrame(anim);const start={...camera},time=performance.now()
    function step(now){const f=Math.min(1,(now-time)/310),e=1-(1-f)**3
      Object.assign(camera,{x:start.x+(x-start.x)*e,y:start.y+(y-start.y)*e,z:start.z*(z/start.z)**e})
      update();if(f<1)anim=requestAnimationFrame(step)}
    anim=requestAnimationFrame(step)
  }
  function atZoom(z,x=width/2,y=height/2){
    cancelAnimationFrame(anim);const [wx,wy]=unproject(x,y)
    zoomTarget=componentAt(wx,wy)
    camera.z=Math.min(14,Math.max(.8,z));camera.x=wx-(x-width/2)/scale();camera.y=wy-(y-height/2)/scale();update()
  }
  function title(g,x,y,text,size,color,anchor='middle',weight=600,max=Infinity){
    const t=svg('text',{x,y,'text-anchor':anchor,'font-size':size,fill:color,'font-weight':weight},g,text)
    if (max<Infinity && Array.from(text).reduce((a,c)=>a+(c.charCodeAt(0)>255?1:.59),0)*size>max){t.setAttribute('lengthAdjust','spacingAndGlyphs');t.setAttribute('textLength',max)}
    return t
  }
  function bounds(n,l) {
    const w=l===0?Math.min(n.w-12,151):l===1?Math.min(n.w-8,119):n.w
    const h=l===0?51:l===1?23:n.h
    return {cx:n.cx,cy:n.cy,w,h}
  }
  function attach(a,b){const dx=b.cx-a.cx,dy=b.cy-a.cy,f=1/Math.max(Math.abs(dx)/(a.w/2),Math.abs(dy)/(a.h/2),.0001);return [a.cx+dx*f,a.cy+dy*f]}
  function road(g,a,b,k,label,l,active,reverse){
    const A=bounds(index.get(a),l),B=bounds(index.get(b),l),[x,y]=attach(A,B),[u,v]=attach(B,A)
    const d=Math.hypot(u-x,v-y)||1,bend=reverse?(l===0?60:9):0,mx=(u+x)/2-(v-y)/d*bend,my=(v+y)/2+(u-x)/d*bend
    const sw=l===0?2.1:l===1?1.1:.63
    const path=svg('path',{d:`M${x},${y} Q${mx},${my} ${u},${v}`,fill:'none',stroke:kinds[k][1],'stroke-width':sw,'stroke-opacity':active?.95:l===0?.88:.32,'marker-end':`url(#arrow-${k})`},g)
    if(k==='own')path.setAttribute('stroke-dasharray',`${sw*4} ${sw*2.5}`)
    if(l===0){const tx=(x+2*mx+u)/4,ty=(y+2*my+v)/4-4
      const text=title(g,tx,ty,label,9,kinds[k][1]);text.style.paintOrder='stroke';text.setAttribute('stroke','#f3f5ef');text.setAttribute('stroke-width',3)}
  }
  function render(){
    world.replaceChildren();const l=Math.min(level,2)
    const zones=svg('g',{},world),roads=svg('g',{class:'road'},world),pins=svg('g',{},world)
    for(const id of [...regionIds,...(l?districtIds:[])]){
      const n=index.get(id),parent=n.type===0
      svg('rect',{x:n.x,y:n.y,width:n.w,height:n.h,rx:parent?13:5,fill:parent?n.fill:'#ffffff','fill-opacity':parent?.9:.44,stroke:n.color,'stroke-opacity':parent?.47:.25,'stroke-width':parent?1.35:.7},zones)
      if(n.type<l)title(zones,n.x+(parent?10:4),n.y+(parent?15:9),n.name,parent?10:6.4,n.color,'start',700)
    }
    // Unlabelled footprints keep the next level recognizable while zooming.
    // 浅色轮廓预示下一层的位置，让连续缩放时仍能辨认地标。
    if(l<2)for(const id of (l===0?districtIds:componentIds)){
      const n=index.get(id)
      svg('rect',{x:n.x,y:n.y,width:n.w,height:n.h,rx:l===0?5:2,fill:n.color,'fill-opacity':.055,stroke:n.color,'stroke-width':.6,'stroke-opacity':.14},zones)
    }
    const all=l===0?summary:atlasLinks.map(([a,b,k,zh,us])=>[ancestor(a,l),ancestor(b,l),k,en?us:zh])
    const unique=new Map();for(const edge of all){const [a,b,k]=edge;if(a!==b)unique.set([a,b,k].join('|'),edge)}
    const activePeer=selection?ancestor(selection,l):null,near=new Set([activePeer])
    const directions=new Set(Array.from(unique.values(),([a,b])=>a+'|'+b))
    for(const [a,b,k,label] of unique.values()){
      const active=a===activePeer||b===activePeer
      if(active){near.add(a);near.add(b)}
      if(!activePeer||active)road(roads,a,b,k,label,l,active,directions.has(b+'|'+a))
    }
    for(const id of [regionIds,districtIds,componentIds][l]){
      const n=index.get(id),b=bounds(n,l),on=id===activePeer
      const g=svg('g',{'data-id':id,tabindex:0,role:'button','aria-label':n.name,class:activePeer&&!near.has(id)?'dim':''},pins)
      svg('title',{},g,n.name+' · '+(n.desc||tr('点选放大','Select to zoom')))
      svg('rect',{x:b.cx-b.w/2,y:b.cy-b.h/2,width:b.w,height:b.h,rx:l===0?6:l===1?4:2,fill:on?'#193c40':'#fff',stroke:n.color,'stroke-width':on?1.7:l===0?1.6:.7,class:'pin'},g)
      if(l===0){title(g,b.cx,b.cy-1,n.name,16,n.color,'middle',700,b.w-7);title(g,b.cx,b.cy+14,n.sub+' · '+n.count,8.7,'#526969')}
      else if(l===1){title(g,b.cx,b.cy+3,n.name+' · '+n.items.length,8.3,n.color,'middle',650,b.w-6)}
      else {title(g,b.cx,b.cy+(level===3?-.4:1.9),n.name+(level===2&&atlasBehaviors[id]?' ⊕':''),5.7,on?'white':'#1b3940','middle',650,b.w-4)
        if(level===3)title(g,b.cx,b.cy+4.9,n.path.split('/').pop(),4.2,on?'#b9ddd1':'#607870','middle',500,b.w-4)}
    }
  }
  // A local detail lens uses the component's world position. Only its labels
  // use screen-sized units so methods stay readable on a phone.
  // 局部详图锚定组件的世界坐标；文字使用屏幕尺寸，避免手机上无法辨认。
  let zoomTarget=null,lens=null,lensOwner=null
  function componentAt(x,y){
    return componentIds.find(id=>{const n=index.get(id);return Math.abs(x-n.cx)<=n.w/2+1&&Math.abs(y-n.cy)<=n.h/2+1})
  }
  function entryUrl(s){return `atlas-entries-${en?'en':'zh'}.html#${s.ref}`}
  function updateLens(){
    let id=selection||zoomTarget||componentAt(camera.x,camera.y)
    const n=index.get(id)
    if(n){const [x,y]=project(n.cx,n.cy);if(x<0||x>width||y<0||y>height)id=componentAt(camera.x,camera.y)}
    const steps=level===3&&atlasBehaviors[id]
    if(!steps){lens?.remove();lens=null;lensOwner=null;return}
    if(lensOwner!==id||!lens?.isConnected){
      lens?.remove();lens=svg('g',{'data-behavior':id},world);lensOwner=id
      const h=56+(steps.length-1)*32,w=Math.min(328,width-28)
      svg('rect',{x:-w/2,y:-h/2,width:w,height:h,rx:9,fill:'#f7fcf8',stroke:'#087362','stroke-width':2},lens)
      title(lens,0,-h/2+16,index.get(id).name+' · '+tr('行为入口','Behavior entry'),11,'#236557')
      steps.forEach((s,i)=>{
        const y=-h/2+23+i*32,left=-w/2+(i?27:9),right=w/2-9
        if(i)svg('path',{d:`M${-w/2+16},${-h/2+49} V${y+13} H${left-1}`,stroke:'#39786c',fill:'none','marker-end':'url(#arrow-call)'},lens)
        const a=svg('a',{href:entryUrl(s),target:'_blank',rel:'noopener',tabindex:0,'aria-label':s.owner+'::'+s.symbol},lens)
        svg('rect',{x:left,y,width:right-left,height:27,rx:4,fill:i?'#fff':'#d9f0e2',stroke:'#a4cabb'},a)
        title(a,left+6,y+11,(i?i+'. ':'')+(en?s.en:s.zh),11,'#194d43','start',650,right-left-12)
        title(a,left+6,y+23,s.owner+'::'+s.symbol,10,'#42645e','start',500,right-left-12)
      })
    }
    const pin=index.get(id);lens.setAttribute('transform',`translate(${pin.cx} ${pin.cy}) scale(${1/scale()})`)
  }
  function update(force=false){
    if(!width||!height)return
    const next=layer()
    if(force||level!==next){level=next;render()}
    world.setAttribute('transform',`translate(${width/2} ${height/2}) scale(${scale()}) translate(${-camera.x} ${-camera.y})`)
    updateLens()
    $('level').textContent=`${camera.z.toFixed(1)}×  ·  ${labels[level]}`
    if(picker.selectedIndex!==level)picker.selectedIndex=level
    const [x,y]=unproject(0,0);const rect=$('viewport')
    for(const [k,v] of Object.entries({x,y,width:width/scale(),height:height/scale()}))rect.setAttribute(k,v)
  }
  function clearInfo(){selection=null;zoomTarget=null;$('info').hidden=true;level=-1}
  function showInfo(n){
    const p=$('info');p.hidden=false;p.replaceChildren()
    const close=html('button','×','close');close.ariaLabel=tr('关闭','Close');close.onclick=()=>{clearInfo();update()};p.append(close)
    p.append(html('span',index.get(n.r).name+' / '+index.get(n.d).name,'eyebrow'),html('h2',n.name),html('p',n.desc))
    if(layered){
      const owner=systemRegions.find(([id])=>id===owners.get(n.id))[1]
      const link=html('a',tr('查看系统归属：','System owner: ')+owner)
      link.href=`spear-atlas-${en?'en':'zh'}.html#${n.id}`;p.append(link,document.createElement('br'))
    }
    const a=html('a',n.path+' ↗');a.href='../../'+n.path;a.target='_blank';a.rel='noopener';p.append(a)
    if(atlasBehaviors[n.id]){
      const go=html('button',tr('定位行为与调用入口','Locate behavior and calls'),'neighbor')
      go.onclick=()=>focus(n.id);p.append(go)
    }
    p.append(html('h3',tr('相邻组件 · 点选定位','Neighbors · select to locate')))
    for(const [a,b,k,zh,us] of atlasLinks){if(a!==n.id&&b!==n.id)continue
      const peer=index.get(a===n.id?b:a),button=html('button',(a===n.id?'→ ':'← ')+peer.name+' · '+(en?us:zh),'neighbor')
      button.title=kinds[k][0];button.onclick=()=>focus(peer.id);p.append(button)}
    level=-1
  }
  // Preserve the world point under the pointer (or midpoint of two touches).
  // 滚轮与双指手势都以指针或双指中点对应的世界坐标为锚点。
  const pointers=new Map();let tap=null,basis=null
  function pos(e){const r=map.getBoundingClientRect();return {x:e.clientX-r.left,y:e.clientY-r.top}}
  function gesture(){
    const [a,b]=pointers.values();if(!a)return null
    const x=b?(a.x+b.x)/2:a.x,y=b?(a.y+b.y)/2:a.y
    return {x,y,d:b?Math.max(1,Math.hypot(a.x-b.x,a.y-b.y)):1}
  }
  function resetBasis(){const g=gesture();basis=g?{...g,anchor:unproject(g.x,g.y),z:camera.z}:null}
  map.onpointerdown=e=>{if(e.button!==0)return;cancelAnimationFrame(anim);const p=pos(e);pointers.set(e.pointerId,p);tap=pointers.size===1?{...p,id:e.target.closest('[data-id]')?.dataset.id}:null
    if(!e.target.closest('a'))map.setPointerCapture(e.pointerId);resetBasis()}
  map.onpointermove=e=>{if(!pointers.has(e.pointerId)||!basis)return
    const p=pos(e);pointers.set(e.pointerId,p);if(tap&&Math.hypot(p.x-tap.x,p.y-tap.y)>5)tap=null
    const g=gesture();zoomTarget=pointers.size>1?componentAt(...basis.anchor):null;camera.z=Math.max(.8,Math.min(14,basis.z*g.d/basis.d))
    camera.x=basis.anchor[0]-(g.x-width/2)/scale();camera.y=basis.anchor[1]-(g.y-height/2)/scale();update()}
  function activate(id){const n=index.get(id);if(n.type<2)focus(id,false);else{selection=id;showInfo(n);update()}}
  map.onpointerup=e=>{if(!pointers.has(e.pointerId))return;const id=tap?.id;pointers.delete(e.pointerId);tap=null;resetBasis();if(id)activate(id)}
  map.onpointercancel=e=>{pointers.delete(e.pointerId);tap=null;resetBasis()}
  map.addEventListener('wheel',e=>{e.preventDefault();const p=pos(e),dy=e.deltaY*(e.deltaMode===1?16:e.deltaMode===2?height:1);atZoom(camera.z*Math.exp(-Math.max(-300,Math.min(300,dy))*.0024),p.x,p.y)},{passive:false})
  map.onkeydown=e=>{
    const id=e.target.closest('[data-id]')?.dataset.id
    if(id&&(e.key==='Enter'||e.key===' ')){e.preventDefault();activate(id);return}
    if(['+','=','-','Home','ArrowLeft','ArrowRight','ArrowUp','ArrowDown'].includes(e.key)){
      e.preventDefault();cancelAnimationFrame(anim)
      if(e.key==='Home')return reset()
      if(e.key.length===1)return atZoom(camera.z*(e.key==='-'?1/1.35:1.35))
      const step=90/scale();camera.x+=({'ArrowLeft':-step,'ArrowRight':step}[e.key]||0);camera.y+=({'ArrowUp':-step,'ArrowDown':step}[e.key]||0);update()}
  }
  function reset(){clearInfo();fly(W/2,H/2,1)}
  $('fit').onclick=reset;$('plus').onclick=()=>atZoom(camera.z*1.45);$('minus').onclick=()=>atZoom(camera.z/1.45)
  for(const [id,zh,us] of [['fit','回到全图','Fit whole map'],['plus','放大','Zoom in'],['minus','缩小','Zoom out']])$(id).ariaLabel=$(id).title=tr(zh,us)
  const mini=$('mini')
  mini.setAttribute('viewBox',`0 0 ${W} ${H}`)
  for(const id of regionIds){const n=index.get(id);svg('rect',{x:n.x,y:n.y,width:n.w,height:n.h,rx:13,fill:n.fill,stroke:n.color,'stroke-width':7},mini)}
  svg('rect',{id:'viewport',fill:'#13735e','fill-opacity':.1,stroke:'#145844','stroke-width':9},mini)
  mini.onclick=e=>{const p=new DOMPoint(e.clientX,e.clientY).matrixTransform(mini.getScreenCTM().inverse());fly(p.x,p.y,camera.z)}
  mini.ariaLabel=tr('导航小地图','Navigation minimap')
  const query=$('query'),results=$('results')
  query.placeholder=query.ariaLabel=tr('搜索组件、职责或源码路径…','Search components, roles or paths…')
  query.oninput=()=>{results.replaceChildren();const q=query.value.trim().toLowerCase();if(!q)return
    const all=componentIds.filter(id=>atlasCatalog[id].join(' ').toLowerCase().includes(q)).sort((a,b)=>Number(index.get(b).name.toLowerCase()===q)-Number(index.get(a).name.toLowerCase()===q))
    if(!all.length)results.append(html('p',tr('没有匹配组件','No matching components')))
    for(const id of all){const n=index.get(id),b=html('button',n.name+' · '+index.get(n.d).name)
      b.onclick=()=>{query.value='';results.replaceChildren();focus(id)};results.append(b)}}
  query.onkeydown=e=>{if(e.key==='Enter')results.querySelector('button')?.click();if(e.key==='Escape'){query.value='';results.replaceChildren()}}
  $('hint').textContent=tr('滚轮或双指缩放 · 拖动平移 · 点选区域深入','Scroll or pinch to zoom · drag to pan · select a region to dive in')
  map.ariaLabel=tr('Spear 可缩放架构地图','Spear zoomable architecture map')
  new ResizeObserver(()=>{cancelAnimationFrame(paint);paint=requestAnimationFrame(resize)}).observe(map);resize()
  // Stable links open a named area without changing its map coordinates.
  // 固定链接直接定位到子域，不改变组件的地图坐标。
  const openAnchor=()=>{const id=location.hash.slice(1);if(index.has(id))focus(id)}
  openAnchor();window.addEventListener('hashchange',openAnchor)
})()
