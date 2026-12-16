function describe(v: string): string;
function describe(v: number): string;
function describe(v: any): string {
    if (typeof v == "string") {
        return "text:" + v;
    }
    return "number";
}
console.log(describe("hi"));
console.log(describe(42));
