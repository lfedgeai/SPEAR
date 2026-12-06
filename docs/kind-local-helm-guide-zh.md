# SPEAR 本地 Kind + Helm 快速指南

本文档给出一条面向本地开发与验证的最短路径：使用 `kind` 创建本地 Kubernetes 集群，并通过 Helm 的 dev overlay 部署一套接近 `docker compose` 体验的 SPEAR 栈。

当前这条路径默认会部署：

- `rustfs`
- `sms`
- `spearlet`

目标是让本地 Kubernetes 验证体验尽量贴近当前 Compose 拓扑，而不是提前定义生产部署方案。

## 适用场景

- 想在本地快速验证 Helm chart 是否可工作
- 想在 Kubernetes 环境中体验接近 Compose 的默认拓扑
- 想验证 `sms`、`spearlet`、`rustfs` 的基础联通性

## 前置依赖

请先确保本机已经安装并可正常运行：

- `docker`
- `kind`
- `kubectl`
- `helm`

可选自检命令：

```bash
kind version
kubectl version --client=true
helm version --short
docker version
```

## 第一步：创建 kind 集群

建议单独使用一个本地测试集群名，例如 `spear-dev`：

```bash
kind create cluster --name spear-dev
```

如果集群已经存在，可以跳过这一步。

## 第二步：构建本地镜像

当前 Helm dev overlay 默认使用以下镜像名：

- `spear-sms:latest`
- `spear-spearlet:latest`

为了更快完成本地验证，推荐先使用更接近开发体验的 debug 构建：

```bash
docker build \
  -f deploy/docker/sms/Dockerfile \
  --build-arg CARGO_BUILD_PROFILE=dev \
  --build-arg CARGO_OUTPUT_DIR=debug \
  -t spear-sms:latest .

docker build \
  -f deploy/docker/spearlet/Dockerfile \
  --build-arg CARGO_BUILD_PROFILE=dev \
  --build-arg CARGO_OUTPUT_DIR=debug \
  -t spear-spearlet:latest .
```

如果你希望验证更接近正式发布的镜像，也可以省略这些 build arg，直接走默认构建路径，只是首次冷构建会慢很多。

## 第三步：把镜像加载到 kind

```bash
kind load docker-image --name spear-dev \
  spear-sms:latest \
  spear-spearlet:latest
```

这一步很重要。`kind` 里的节点容器默认无法直接使用你本机 Docker 镜像缓存里的镜像，必须显式加载。

## 第四步：使用 Helm dev overlay 安装

当前本地 kind 验证推荐使用 `values-dev.yaml`：

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml
```

这个 overlay 默认会：

- 启用内置 `rustfs`
- 让 `sms` 默认使用 `rustfs` 对象存储
- 把 `sms` / `spearlet` 镜像显式覆盖回本地开发镜像 `spear-sms:latest` 与 `spear-spearlet:latest`
- 使用更接近 Compose 的 dev 数据路径与行为

## 第五步：等待 Pod Ready

```bash
kubectl -n spear wait \
  --for=condition=Ready \
  pod \
  -l app.kubernetes.io/instance=spear \
  --timeout=300s
```

查看当前 Pod 状态：

```bash
kubectl -n spear get pods -o wide
```

正常情况下应能看到：

- `spear-spear-rustfs-0`
- `spear-spear-sms-0`
- `spear-spear-spearlet-*`

## 第六步：本地访问

### 访问 SMS HTTP 与 Web Admin

```bash
kubectl -n spear port-forward svc/spear-spear-sms 18080:8080 18082:8081
```

访问地址：

- Console: <http://127.0.0.1:18080/console>
- Health: <http://127.0.0.1:18080/health>
- Swagger UI: <http://127.0.0.1:18080/swagger-ui>
- Web Admin: <http://127.0.0.1:18082/>

### 访问 RustFS

```bash
kubectl -n spear port-forward svc/spear-spear-rustfs 19000:9000 19001:9001
```

用于本地联通性检查的端口：

- API: <http://127.0.0.1:19000>
- Console Port: <http://127.0.0.1:19001>

### 访问 SPEARlet 健康检查

```bash
kubectl -n spear port-forward svc/spear-spear-spearlet 18081:8081
```

访问地址：

- SPEARlet Health: <http://127.0.0.1:18081/health>

## 第七步：快速验证

可以直接使用以下命令做基础验证：

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
curl -fsS http://127.0.0.1:18081/health
```

如果主链路正常，通常可以观察到：

- `sms /health` 返回 `healthy`
- `spearlet /health` 返回 `healthy`
- Console 与 Web Admin 返回 `200 OK`

也建议补看一下日志：

```bash
kubectl -n spear logs spear-spear-sms-0 --tail=80
kubectl -n spear logs spear-spear-rustfs-0 --tail=80
kubectl -n spear logs deploy/spear-spear-spearlet --tail=80
```

在 `sms` 日志中，看到类似下面内容通常说明主链路已经工作：

- `SMS server started successfully`
- `SPEARlet registered`

## HTTPS 说明

如果你希望在 kind 中继续验证 HTTPS，请在 dev overlay 之外再叠加：

- `deploy/helm/spear/values-dev-https.yaml`

这条路径依赖：

- 集群里已安装 Ingress Controller
- 已创建 TLS Secret
- 本地 hosts / DNS 已把 `spear.local` 指向 Ingress 入口

推荐优先使用“宿主机 `443` 直连”的方式；如果现有 kind 集群不方便重建，再退回到本地 `8443` 端口转发。

### 方案 A：映射宿主机 `80/443`，直接访问 `https://spear.local`

如果你还没有创建 kind 集群，推荐改用下面这份配置：

```yaml
# kind-spear-https.yaml
kind: Cluster
apiVersion: kind.x-k8s.io/v1alpha4
nodes:
  - role: control-plane
    extraPortMappings:
      - containerPort: 80
        hostPort: 80
        protocol: TCP
      - containerPort: 443
        hostPort: 443
        protocol: TCP
```

然后创建集群：

```bash
kind create cluster --name spear-dev --config kind-spear-https.yaml
```

接着安装 `ingress-nginx`：

```bash
kubectl apply -f https://raw.githubusercontent.com/kubernetes/ingress-nginx/main/deploy/static/provider/kind/deploy.yaml
kubectl -n ingress-nginx wait \
  --for=condition=Ready \
  pod \
  -l app.kubernetes.io/component=controller \
  --timeout=300s
```

然后创建 `spear-dev-tls` Secret。

如果只是临时验证，可以先生成自签名证书：

```bash
openssl req -x509 -nodes -days 365 -newkey rsa:2048 \
  -keyout spear.local.key \
  -out spear.local.crt \
  -subj "/CN=spear.local"
```

创建 TLS Secret：

```bash
kubectl -n spear create secret tls spear-dev-tls \
  --cert=spear.local.crt \
  --key=spear.local.key
```

再用 `dev + https` overlay 安装：

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml
```

最后把 `spear.local` 指向本机：

```bash
echo "127.0.0.1 spear.local" | sudo tee -a /etc/hosts
```

这样就可以直接访问：

- `https://spear.local/console`
- `https://spear.local/admin`

### 方案 B：保留现有 kind 集群，转发到本地 `8443`

如果你已经有现成的 kind 集群，且没有把宿主机 `80/443` 映射进去，可以继续安装 `ingress-nginx`，然后把 Ingress Controller 的 `443` 端口转发到本机：

```bash
kubectl apply -f https://raw.githubusercontent.com/kubernetes/ingress-nginx/main/deploy/static/provider/kind/deploy.yaml
kubectl -n ingress-nginx wait \
  --for=condition=Ready \
  pod \
  -l app.kubernetes.io/component=controller \
  --timeout=300s

kubectl -n ingress-nginx port-forward svc/ingress-nginx-controller 8443:443
```

同样创建 `spear-dev-tls` Secret，并使用：

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml
```

再配置 hosts：

```bash
echo "127.0.0.1 spear.local" | sudo tee -a /etc/hosts
```

访问地址变成：

- `https://spear.local:8443/console`
- `https://spear.local:8443/admin`

### HTTPS 验证

如果你使用的是自签名证书，浏览器出现不受信任提示是正常现象。命令行可以先用 `curl -k` 验证：

```bash
curl -kI https://spear.local/console
curl -kI https://spear.local/admin
```

如果你走的是 `8443` 方案：

```bash
curl -kI https://spear.local:8443/console
curl -kI https://spear.local:8443/admin
```

如果你希望本地浏览器也有更好的体验，建议使用 `mkcert` 为 `spear.local` 生成本地可信证书，再替换上面的自签名证书。

更完整的边界与设计背景可以参考：

- [Helm V2 Skeleton](./helm-v2-skeleton-zh.md)

## 常见问题

### 1. Pod 一直起不来

先看事件和日志：

```bash
kubectl -n spear describe pod spear-spear-sms-0
kubectl -n spear logs spear-spear-sms-0
```

常见原因包括：

- 镜像没有正确 `kind load`
- 本地镜像 tag 与 values 配置不一致
- 首次启动时对象存储或本地卷权限异常

### 2. 页面打不开

优先检查：

- `port-forward` 命令是否仍在运行
- 对应 Pod 是否已经 `Ready`
- 本地端口是否被其他进程占用

### 3. 想重新部署

可以直接重复执行：

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  -f deploy/helm/spear/values-dev.yaml
```

## 清理环境

删除 Helm release：

```bash
helm uninstall spear -n spear
```

删除 kind 集群：

```bash
kind delete cluster --name spear-dev
```

## 推荐阅读

- [Helm V2 Skeleton](./helm-v2-skeleton-zh.md)
