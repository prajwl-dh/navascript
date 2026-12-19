// unchanged) because NavaScript arrays are fixed-length — the one place the
// semantics deliberately differ from JavaScript's mutating versions.
let xs: number[] = [3, 1, 2];
console.log(xs.includes(1));
console.log(xs.indexOf(2));
console.log(xs.join("-"));
console.log(xs.slice(1).length);
console.log(xs.concat([4]).length);
console.log(xs.length);
console.log(xs.at(-1));
console.log(xs.at(99));
console.log(xs.map((n: number) => n * 2).join(","));
console.log(xs.filter((n: number) => n > 1).join(","));
console.log(xs.reduce((acc: number, n: number) => acc + n, 0));
console.log(xs.some((n: number) => n > 2));
console.log(xs.every((n: number) => n > 0));
console.log(xs.find((n: number) => n == 1));
console.log(xs.find((n: number) => n == 99));
xs.forEach((n: number) => console.log(n));
let words: string[] = ["alpha", "beta"];
console.log(words.includes("beta"));
console.log(words.indexOf("alpha"));
