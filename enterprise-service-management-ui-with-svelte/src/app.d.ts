declare global {
  namespace App {
    interface Locals {
      /** The PASETO from the httpOnly cookie; server-side only. */
      token: string | null;
    }
    interface PageData {
      title?: string;
    }
  }
}

export {};
