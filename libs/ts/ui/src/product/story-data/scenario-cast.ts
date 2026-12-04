export const scenarioAgents = {
  emea: { id: "emea-reconciliation", name: "Reconciliation helper for EMEA" },
  internationalLaunch: {
    id: "international-launch",
    name: "Alexandria-Cassandra Montemayor-Worthington · ملفات إطلاق الخدمة",
    harness: "codex",
    tone: "tint-1",
  },
} as const;

export const scenarioPeople = {
  bartholomew: {
    id: "bartholomew",
    name: "Bartholomew Featherstonehaugh-Smythe",
    initials: "B",
  },
  zoe: { id: "zoe", name: "Zoë Müller-Lüdenscheidt", initials: "Z" },
  maximiliana: {
    id: "maximiliana",
    name: "Maximiliana Oyelaran-Featherstonehaugh",
    initial: "M",
  },
  remy: {
    id: "remy",
    name: "Remy Vale",
    initial: "R",
    email: "remy@rowanfield.example",
  },
  maria: {
    id: "maria-fernanda",
    name: "Maria-Fernanda Oliveira-Castellanos",
    initial: "M",
  },
  noor: { id: "noor-haddad", name: "Noor Haddad", initial: "N" },
  li: { id: "li", name: "李", initial: "李" },
} as const;

export const longOrganization = {
  name: "Rowanfield Holdings International Research & Development",
  slug: "rowanfield-holdings-international",
} as const;

export const internationalOrganization = {
  name: "株式会社ローワンフィールド",
  slug: "rowanfield-international",
} as const;
