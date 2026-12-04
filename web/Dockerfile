# La web se compila en el Mac (npm run build): las herramientas de compilación de Astro usan
# instrucciones AVX que el procesador del servidor no tiene. Aquí solo se ejecuta dist/.
FROM node:24-slim
WORKDIR /app
ENV NODE_ENV=production HOST=0.0.0.0 PORT=4321
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --ignore-scripts
COPY dist ./dist
EXPOSE 4321
CMD ["node", "dist/server/entry.mjs"]
