---
name: 05-apps-and-web-frontend
description: Aplicações web SSR/PWA e mobile de alta conversão, Core Web Vitals, SEO técnico, Design Tokens, estados completos de UI, acessibilidade WCAG 2.2 AA e CSP.
---

# Skill 05 — Apps, PWA, Web Frontend & SEO Técnico

## 1. Regras de Engenharia Frontend & UX
1. **Design Tokens & Consistência Visual**:
   - Centralizar cores, tipografia, espaçamento, raios, sombras e transições em variáveis CSS / Design Tokens sem valores mágicos espalhados.
   - Suportar responsividade fluida (`mobile-first`, breakpoints claros, áreas de toque `>= 44x44px`).
2. **Estados Completos de Interface (Zero Tela Quebrada)**:
   - Toda tela ou componente assíncrono implementa obrigatoriamente 5 estados: **Carregando (Skeleton sem layout shift)**, **Vazio (Empty state com CTA claro)**, **Sucesso**, **Erro recuperável (com botão Tentar novamente)** e **Submissão em andamento (botão desabilitado contra duplo clique)**.
3. **Performance & Core Web Vitals**:
   - Metas rígidas: `LCP < 2.5s`, `INP < 200ms`, `CLS < 0.05`.
   - Definir `width`/`height` ou `aspect-ratio` em mídias, lazy-load abaixo da dobra, fontes com `font-display: swap` e bundle JS enxuto sem bibliotecas desnecessárias.
4. **SEO Técnico & PWA**:
   - HTML semântico (`header`, `main`, `nav`, `section`, `article`), hierarquia única de `<h1>`, metadados OpenGraph/Canonical, `sitemap.xml` e dados estruturados `JSON-LD`.
   - Em PWAs: `manifest.webmanifest` completo e Service Worker com cache seguro (jamais cachear endpoints autenticados com PII em cache público compartilhado).
5. **Acessibilidade (WCAG 2.2 AA) & Segurança Client-Side**:
   - Contraste mínimo `4.5:1`, navegação total por teclado (`:focus-visible`, `Escape` fecha modais), `aria-live` em alertas dinâmicos e `<label for>` em 100% dos inputs.
   - Prevenir XSS: proibir `innerHTML` com dados não sanitizados (usar `textContent` / DOM seguro), cookies `HttpOnly; Secure; SameSite=Lax/Strict` e cabeçalho `Content-Security-Policy` estrito.
