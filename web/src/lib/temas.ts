/** Temas: cada uno es un medio distinto (identidad visual propia, no una época). */
export const TEMAS = ["clasico", "noir", "punk", "contemporaneo"] as const;
export type Tema = (typeof TEMAS)[number];
