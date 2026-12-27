// Vertical responsibility map. IDs and edges come from the shared source catalog.
// 纵向职责图。组件标识与连线取自共用的源码目录。
function responsibilityMap(tr, systems, links) {
  // Align responsibility rows; process ownership fixes the horizontal position.
  // 同一职责行纵向对齐，进程归属决定横向位置。
  const sms = (id,zh,en,x,y,w,h,cols)=>[id,'SMS · '+tr(zh,en),tr('控制面','CONTROL PLANE'),'#147559','#e1efe1',x,y,w,h,cols]
  const node = (id,zh,en,x,y,w,h,cols)=>[id,'Spearlet · '+tr(zh,en),tr('执行节点','EXECUTION NODE'),'#765290','#eee7f4',x,y,w,h,cols]
  const regions = [
    ['clientLayer',tr('浏览器客户端','Browser clients'),'WEB','#396c92','#e4eff6',18,38,1404,120,8],
    sms('httpLayer','HTTP 接入','HTTP ingress',18,184,335,130,2),
    sms('apiLayer','RPC 接口','RPC APIs',365,184,335,130,1),
    node('nodeApi','节点接口','Node APIs',740,184,682,130,2),
    sms('useLayer','领域用例','Domain use cases',18,330,682,170,4),
    node('nodeUse','调用与对账','Invoke & reconcile',740,330,682,170,3),
    sms('dataLayer','状态与仓储','State & repositories',18,516,682,200,3),
    node('runtimeLayer','运行时与宿主','Runtime & host',740,516,500,200,4),
    ['guestLayer','Guest SDK','WASM ABI','#396c92','#e4eff6',1250,516,172,200,1],
    sms('processLayer','生命周期','Lifecycle',18,736,682,100,2),
    node('nodeProcess','生命周期','Lifecycle',740,736,682,100,2),
    ['sharedLayer',tr('共享契约与基础设施','Shared contracts & infrastructure'),'SHARED','#9a692c','#f6eddc',18,858,1404,142,7],
  ]
  const districts = []
  const group = (layer,id,zh,en,items) => districts.push([layer,id,zh,en,items])
  const reuse = (layer, ids) => {
    for (const [,id,zh,en,items] of systems.filter(d=>ids.includes(d[1])))
      group(layer,id,zh,en,items)
  }
  // Generated route and protocol groups grow with the original map.
  // 路由与协议分组随原图的生成目录同步增长。
  for (const [owner,id,zh,en,items] of systems) {
    if (owner==='web') group('clientLayer',id,zh,en,items)
    if (id==='guestSdk') group('guestLayer',id,zh,en,items)
    if (id.startsWith('contracts')) group('sharedLayer',id,zh,en,items)
  }
  group('httpLayer','httpEdge','HTTP 接入','HTTP ingress','adminhttp gateway')
  group('httpLayer','adminEdge','管理适配器','Admin adapters','projectAdmin fsAdmin aiadmin credAdmin')
  group('apiLayer','grpcEdge','控制面 RPC','Control-plane RPC','grpc assignrpc')
  group('nodeApi','nodeHttpEdge','节点 HTTP','Node HTTP','nodehttp')
  group('nodeApi','nodeRpcEdge','节点 RPC','Node RPC','localgrpc function instanceapi objectapi')
  group('useLayer','useProject','项目、文件与对象','Projects, files & objects','projectRpc pfs blobs')
  group('useLayer','useTask','Task 生命周期','Task lifecycle','domain register life')
  group('useLayer','useSession','会话与调用提交','Sessions & submission','session admission trigger streamrouter')
  group('useLayer','useConfig','后端与目录权威','Backend & catalog authorities','controlRpc backendService placementService statusService modelViews credState catalogState reportState')
  group('useLayer','useNode','节点与放置','Nodes & placement','nodesvc resources assignments planner')
  group('nodeUse','useSync','节点对账与同步','Node reconciliation','sync assign mcpwatch creds backend reporter')
  group('nodeUse','useExec','执行准入与调度','Admission & dispatch','manager invocation dispatch replicas start scheduler')
  group('nodeUse','materialization','节点物化与上报','Materialization & reporting','materialize fetch archwriter smswriter')
  group('useLayer','useArtifacts','归档与清理','Archives & cleanup','delarchive orphan runrec')
  group('useLayer','useMail','邮箱服务','Mailbox service','mail')
  group('runtimeLayer','runEngine','运行时与引擎','Runtimes & engines','runtime process kube wasm wasmi wasmedge procconn')
  reuse('runtimeLayer',['hostArea','models','externalMcp','audioArea'])
  group('runtimeLayer','runBackend','后端装配与解析','Assembly & resolution','assembly resolver llama vllm')
  group('dataLayer','persistProject','领域仓储','Domain repositories','projects repo fsrepo objmeta consumers backendRepo catalogRepo')
  group('sharedLayer','storagePrimitives','存储原语','Storage primitives','kv content')
  group('dataLayer','persistContent','正文与密文','Content & ciphertext','fscontent cipher')
  reuse('sharedLayer',['kvBackends'])
  reuse('dataLayer',['durableDomain'])
  group('dataLayer','liveState','登记表与句柄','Registries & handles','stream fshandle registry')
  group('runtimeLayer','nodeLive','节点内存状态','Node memory state','state inbox credStore dynBackends')
  group('dataLayer','persistHistory','索引、日志与会话','Indexes, logs & sessions','index artindex logstore sessionstore settings')
  group('processLayer','compose','控制面装配','Control-plane composition','sms service')
  group('processLayer','lifetime','维护与排空','Maintenance & draining','maintenance tracker')
  group('nodeProcess','nodeCompose','节点装配','Node composition','node shared')
  group('nodeProcess','nodeLifetime','工作线程与控制器','Workers & controllers','workers controllers regnode')
  group('sharedLayer','listen','监听与就绪','Listeners & readiness','listeners bound ready')

  const parents = new Map()
  for (const [layer,,,,items] of districts)
    for (const id of items.split(' ')) {
      if (parents.has(id)) throw Error('Duplicate layered component: '+id)
      parents.set(id,layer)
    }
  for (const [,,,,items] of systems)
    for (const id of items.split(' '))
      if (!parents.has(id)) throw Error('Missing layered component: '+id)
  // Overview arrows are actual dependencies, not a mandatory request timeline.
  // 概览箭头来自真实依赖，不代表每个请求都必须依次经过这些步骤。
  const summary = [
    ['projectStorage','fsAdmin'],['fsAdmin','pfs'],['dispatch','runtime'],
    ['pfs','fsrepo'],['trigger','localgrpc'],['gateway','grpc'],['files','pfs'],
    ['function','invocation'],['syslib','host'],
  ].map(([a,b])=>{
    const [,,kind,zh,en]=links.find(e=>e[0]===a && e[1]===b)
    return [parents.get(a),parents.get(b),kind,tr(zh,en)]
  })
  return {regions,districts,summary}
}
