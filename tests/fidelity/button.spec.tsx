import { render } from "@testing-library/react";

export function Button() {
    return <button>hi</button>;
}

test("renders", () => {
    render(<Button />);
});
