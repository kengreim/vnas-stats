FROM node:26-alpine AS build
WORKDIR /app
RUN npm install --global pnpm@12.29.0
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY . .
ARG VITE_API_BASE_URL=https://api.vnas-stats.com
RUN pnpm run build

FROM nginx:alpine
RUN printf '%s\n' 'server { listen 8000; root /usr/share/nginx/html; location / { try_files $uri $uri/ /index.html; } }' > /etc/nginx/conf.d/default.conf
COPY --from=build /app/dist/ /usr/share/nginx/html/
EXPOSE 8000
