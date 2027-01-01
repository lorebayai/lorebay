import type { Doc } from "../tasks/result-reader/document";

const amountCheck = "نحتاج إلى مراجعة المبلغ مع الفريق قبل الموافقة.";

export const rightToLeft = {
  people: ["ليلى منصور", "عمر الخطيب", "سارة حسن", "يوسف إبراهيم", "نور أحمد"],
  titles: {
    short: "سياسة الاسترداد",
    long: "مراجعة سياسة الاسترداد للطلبات الكبيرة قبل إغلاق الحسابات في نهاية الشهر",
    withQuote: 'مراجعة "Refund policy" مع الفريق قبل اعتماد التغييرات النهائية',
  },
  quotes: [amountCheck, "كل خطوة مرتبطة بمصدرها."],
  paragraphs: [
    "راجعت ليلى الطلبات الجديدة وشاركت الملاحظات مع الفريق. ما زالت موافقة واحدة مطلوبة قبل إغلاق المراجعة.",
    "يمكنك قراءة الملف الأصلي ومتابعة التغييرات من المساحة المشتركة.",
  ],
  request: {
    question: "هل نعيد مبلغ $640 للطلب #4821 ضمن المهمة T-41؟",
    refundQuestion: "هل نعيد مبلغ $640 للطلب #4821؟",
    why: "طلب العميل استرداد $640 بعد وصول الشحنة.",
    meanwhile: "أجهّز الرد على الطلب #4821 وأنتظر قرارك.",
    fallback: "بعد Nov 21 يُغلق الطلب #4821 دون استرداد.",
    options: ["استرداد $640 كاملاً", "استرداد 50% فقط", "ارفض الطلب #4821"],
  },
  back: "العودة إلى الطلبات",
  mixedLines: [
    { text: "المهمة", value: "T-41" },
    { text: "الطلب", value: "#4821" },
    { text: "الملف", value: "refund-policy.md" },
    { text: "المبلغ المطلوب", value: "$640" },
    { text: "مدة المراجعة", value: "12 min" },
    { text: "الرابط", value: "lorebay.example.com/rowanfield/research" },
  ],
};

export const rightToLeftResult: Doc = {
  id: "arabic",
  name: "refund-review.md",
  title: "مراجعة سياسة الاسترداد",
  pages: [
    [
      { id: "title", kind: "title", text: "مراجعة سياسة الاسترداد" },
      {
        id: "lead",
        kind: "lead",
        text: "راجعت ليلى الطلب #4821 وأعادت $640 إلى العميل.",
      },
      { id: "heading", kind: "heading", text: "ما تغير هذا الأسبوع؟" },
      {
        id: "answer",
        kind: "answer",
        n: 1,
        ask: rightToLeft.request.question,
        text: [{ was: "لا.", now: "نعم، بعد موافقة قائد الفريق." }],
      },
      {
        id: "english",
        kind: "text",
        text: "Dana approved the $640 refund for #4821.",
      },
      {
        id: "list",
        kind: "list",
        items: ["راجع المهمة T-41.", "Check the returns terms."],
      },
      { id: "field", kind: "field", label: "الطلب", text: "#4821" },
      {
        id: "table",
        kind: "table",
        head: ["الطلب", "المبلغ"],
        rows: [["#4821", "$640"]],
      },
      {
        id: "code",
        kind: "text",
        pre: true,
        text: "refund --order 4821 --amount 640",
      },
    ],
  ],
};

export const rightToLeftThread = {
  comment: `${amountCheck}\nDana approved $640 for #4821.`,
  reply: rightToLeft.request.question,
};
