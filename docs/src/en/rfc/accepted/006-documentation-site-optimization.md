---
title: 'RFC-006: Documentation Site Development'
status: 'accepted'
author: 'Chenxu'
created: '2025-01-05'
updated: '2026-07-05'

issue: '#130'
---

# RFC-006: Documentation Site Development

> **Reference**: See the [RFC Template](../RFC_TEMPLATE.md) for the RFC specification.

## Summary

Establish a YaoXiang documentation site that consolidates scattered documentation and provides
search, navigation, multilingual support, and version switching.

## Motivation

### Why is this feature needed?

Currently, the documentation is scattered across multiple directories and is presented only through
a GitHub README. New users have difficulty finding the information they need, cannot search, and the
Chinese and English documentation is not synchronized.

### Current Problems

```
docs/
├── README.md              # Main index (limited content)
├── tutorial/              # Tutorials
├── guides/               # Guides
├── architecture/          # Architecture documentation
├── design/               # Design documentation
├── examples/             # Examples
├── plans/                # Implementation plans
├── implementation/       # Implementation documentation
├── maintenance/          # Maintenance documentation
└── archived/             # Archive
```

Problems:

1. No unified entry point; relies only on the GitHub README
2. No search
3. No version switching, so users may read outdated documentation
4. `.obsidian` is mixed into version control

## Proposal

### Core Design

```
┌─────────────────────────────────────────────────────────┐
│                    文档站点前端                          │
│  ┌───────────┐ ┌───────────┐ ┌─────────────────────┐   │
│  │ 导航栏    │ │ 侧边栏    │ │ 版本切换下拉菜单     │   │
│  └───────────┘ └───────────┘ └─────────────────────┘   │
└─────────────────────────────────────────────────────────┘
                          │
                          ▼
┌─────────────────────────────────────────────────────────┐
│              VitePress + Starlight                      │
└─────────────────────────────────────────────────────────┘
                          │
                          ▼
┌─────────────────────────────────────────────────────────┐
│              GitHub Pages（托管）                        │
└─────────────────────────────────────────────────────────┘
```

### Directory Structure (Core Design)

```
docs/
├── .vitepress/
│   ├── config.mts              # Site configuration
│   ├── navbar.ts              # Navigation bar configuration
│   └── sidebar/               # Sidebar configuration
│       ├── zh.ts
│       └── en.ts
│
├── public/
│   ├── favicon.ico
│   └── logo.svg
│
├── zh/                        # Chinese documentation
│   ├── index.md               # Chinese homepage
│   ├── getting-started.md
│   ├── tutorial/
│   │   └── README.md
│   ├── reference/
│   │   └── README.md
│   ├── guide/
│   └── contributing.md
│
└── en/                        # English documentation
    ├── index.md
    └── getting-started.md
```

### URL Path Conventions (Core Design)

| Scenario               | URL Format                  | Description                     |
| ---------------------- | --------------------------- | ------------------------------- |
| Latest Chinese version | `/zh/getting-started/`      | Redirects to the latest version |
| Latest English version | `/en/getting-started/`      | Redirects to the latest version |
| Specific version       | `/v0.5/zh/getting-started/` | Version prefix                  |
| Homepage               | `/zh/` or `/en/`            | Language homepage               |

**Version switching design**:

```
版本切换下拉菜单：
├── v0.6 (latest)
├── v0.5
├── v0.4
└── v0.3
```

**Version path conventions** (a key decision that will be difficult to change later):

- Latest: `/zh/xxx/` → Redirect to the latest version
- Specific version: `/v0.5/zh/xxx/` → Pinned version
- Navbar version switching: Switch between combinations of `/v0.5/` and `/zh/`

### Sidebar Conventions

```typescript
// docs/.vitepress/sidebar/zh.ts
export default {
  '/zh/tutorial/': [
    {
      text: '教程',
      items: [
        { text: '快速开始', link: '/zh/getting-started' },
        { text: '基础', link: '/zh/tutorial/basics' },
      ],
    },
  ],
  '/zh/reference/': [
    {
      text: '参考',
      items: [{ text: '内置函数', link: '/zh/reference/builtins' }],
    },
  ],
};
```

### CI/CD Integration

```yaml
# .github/workflows/docs-deploy.yml
name: Deploy Docs

on:
  push:
    branches: [main]
    paths: ['docs/**', '!.obsidian/**']

jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-node@v4
        with:
          node-version: '20'
      - run: npm ci
        working-directory: docs
      - run: npm run build
      - uses: actions/deploy-pages@v4
        with:
          build_dir: docs/.vitepress/dist
```

## Detailed Design

### Navbar Configuration

```typescript
// docs/.vitepress/navbar.ts
export default [
  { text: '开始', link: '/zh/getting-started' },
  { text: '教程', link: '/zh/tutorial/' },
  { text: '参考', link: '/zh/reference/' },
  { text: '设计', link: '/zh/design/' },
  { text: 'GitHub', link: 'https://github.com/yaoxiang-lang/yaoxiang' },
];
```

### Site Configuration

```typescript
// docs/.vitepress/config.mts
import { defineConfig } from 'vitepress';
import starlight from '@astrojs/starlight';

export default defineConfig({
  title: 'YaoXiang',
  description: '一门面向未来的编程语言',

  locales: {
    root: { label: '中文', lang: 'zh-CN', link: '/zh/' },
    en: { label: 'English', lang: 'en-US', link: '/en/' },
  },

  // Local search
  plugins: [
    starlight({
      title: 'YaoXiang',
      localSearch: {},
    }),
  ],

  // Edit link
  editLink: {
    pattern: 'https://github.com/yaoxiang-lang/yaoxiang/edit/main/docs/:path',
  },
});
```

## Trade-offs

### Advantages

- A professional documentation site improves the project's image
- Users can quickly find the information they need
- Free local search is sufficient
- Multilingual support serves the international community
- Version switching prevents users from reading outdated documentation

### Disadvantages

- Maintenance cost: Site configuration must be maintained
- Technology stack overhead: Node.js

## Alternatives

| Option      | Why it was not selected               |
| ----------- | ------------------------------------- |
| GitHub Wiki | Poor search and limited customization |
| README only | No search or navigation               |
| Docusaurus  | Relatively heavy and slow startup     |

## Implementation Strategy

### Phase Breakdown

| Phase | Content                                                | Status  |
| ----- | ------------------------------------------------------ | ------- |
| P0    | Initialize VitePress + Starlight configuration         | Pending |
| P0    | Configure the directory structure, navbar, and sidebar | Pending |
| P0    | Migrate the README and Quick Start                     | Pending |
| P0    | Automatically deploy to GitHub Pages through CI/CD     | Pending |
| P1    | Migrate tutorials and reference documentation          | Pending |
| P1    | Configure the version switching menu                   | Pending |
| P2    | Add English documentation                              | Pending |

### Dependencies

No external RFC dependencies

### Risks

| Risk         | Impact | Mitigation                                |
| ------------ | ------ | ----------------------------------------- |
| Content loss | High   | Create a complete backup before migration |

## Open Questions

**None** - All decisions have been made

---

## Appendix

### Appendix A: Design Decision Record

| Decision               | Decision                   | Date       | Recorded by |
| ---------------------- | -------------------------- | ---------- | ----------- |
| SSG selection          | VitePress + Starlight      | 2025-02-07 | Chenxu      |
| Hosting platform       | GitHub Pages               | 2025-02-07 | Chenxu      |
| Search solution        | Local search               | 2025-02-07 | Chenxu      |
| Multilingual structure | `/zh/` and `/en/` prefixes | 2025-02-07 | Chenxu      |
| Version path           | `/v0.5/zh/` format         | 2025-02-07 | Chenxu      |

---

## References

- [VitePress Documentation](https://vitepress.dev/)
- [Starlight Documentation](https://starlight.astro.build/)
