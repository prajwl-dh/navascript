// `switch` with strict-equality dispatch, fallthrough, `break`, `continue`
// (targeting an enclosing loop), boxed `any` values and object identity.
function grade(n: number): string {
    switch (n) {
        case 1:
            return "one";
        case 2:
            return "two";
        case 3:
            return "three";
        default:
            return "other";
    }
}
console.log(grade(1));
console.log(grade(3));
console.log(grade(99));
let s = "b";
switch (s) {
    case "a":
        console.log("A");
        break;
    case "b":
        console.log("B");
    case "c":
        console.log("C");
        break;
    default:
        console.log("D");
}
for (let i = 0; i < 3; i = i + 1) {
    switch (i) {
        case 1:
            continue;
        default:
            console.log(i);
    }
}
let obj = { x: 1 };
switch (obj) {
    case obj:
        console.log("same object");
        break;
    default:
        console.log("different");
}
switch (null) {
    case undefined:
        console.log("undef");
        break;
    case null:
        console.log("null");
        break;
}
