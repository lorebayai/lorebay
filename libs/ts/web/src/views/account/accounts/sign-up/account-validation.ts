import { z } from "zod";

export const passwordRule = "Use at least 12 characters.";
export const samePasswordMessage =
  "Choose a password you don't use here already.";

export const emailInput = z
  .string()
  .trim()
  .min(1, "Enter your email address.")
  .pipe(
    z.email({
      pattern: /^[^\s@]+@[^\s@]+\.[^\s@]+$/,
      error: "Enter an email address like maya@lorebay.example.com.",
    }),
  );

export const signInInput = z.object({
  login: z.string().trim().min(1, "Enter your username or email."),
  password: z.string().min(1, "Enter your password."),
});

export const newPasswordInput = z
  .string()
  .min(12, passwordRule)
  .max(128, "Use at most 128 characters.");

export const signUpInput = z.object({
  name: z.string().trim().min(1, "Enter your name."),
  email: emailInput,
  password: newPasswordInput,
});

export const retryMessage = "Try again in a minute.";
