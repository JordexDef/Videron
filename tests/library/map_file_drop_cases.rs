// Kept in drop order. The sixth document must begin the second row.
const MAP_DROP_FILES: [(&str, &str, &str); 6] = [
    (
        "Карта.json",
        "json",
        "{\"порт\":\"Север\",\"глубина\":14}\n",
    ),
    ("Курс.py", "python", "# План рейса\nheading = 127\n"),
    ("Порты.csv", "csv", "Порт,Код\nСевер,12\n"),
    ("Ветер.tsv", "tsv", "Час\tСкорость\n08:00\t9\n"),
    ("Сводка.sql", "sql", "SELECT 12 AS depth\n"),
    ("Заметки.txt", "text", "Проверить глубину на входе.\n"),
];

const MAP_DROP_ANCHOR: (i32, i32) = (147, 92);
const MAP_DROP_POINT: (i32, i32) = (-196, -80);
