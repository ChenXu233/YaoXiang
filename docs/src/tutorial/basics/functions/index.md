---
title: '函数定义与调用'
description: '用统一的绑定语法定义函数，理解表达式体、块体与 return'
---

# 函数定义与调用

函数是类型为函数类型的绑定：

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b
```

它沿用了 `name: type = value` 的形式：名字是 `add`，类型是 `(a: Int, b: Int) -> Int`，值是函数本体。

## 表达式形式

值是一个表达式时，表达式的值就是返回值：

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b
square: (x: Int) -> Int = x * x
greet: (name: String) -> String = "你好, " + name
```

## 块形式

函数体是 `{}` 块时，块的最后一个表达式给出返回值；`return` 用于提前结束函数：

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1
    }
    n * factorial(n - 1)
}
```

`return` 退出最近的函数边界，穿过它所在的 `if`、循环或其他块。

## 调用

按位置传参：

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

result = add(1, 2)       // 3
```

也可以按参数名传参：

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

result = add(a = 3, b = 5)     // 8
result2 = add(b = 5, a = 3)    // 8
result3 = add(3, b = 5)        // 8
```

## 参数与类型

参数写在签名中，带名字与类型：

```yaoxiang
multiply: (a: Int, b: Int) -> Int = a * b
```

Lambda 头中的参数名由实现方决定；参数类型可以从签名或调用上下文推断时，可以不写类型：

```yaoxiang
double = (x) => x * 2

apply: (op: (Int) -> Int, value: Int) -> Int = op(value)
result = apply((x) => x + 10, 5)
```

## 无参函数与入口

```yaoxiang
hello: () -> Void = {
    print("Hello!")
}

hello()
```

在没有 yaoxiang.toml 的单文件脚本中，顶层语句依次执行，`main` 也是普通绑定。创建了项目之后，`main`
是可执行入口：

```yaoxiang
main: () -> Void = {
    print("Hello, YaoXiang!")
}
```

## 方法

给类型定义方法时，把方法名写成 `Type.method`，并在第一个参数写 `self`：

```yaoxiang
Point: Type = { x: Float, y: Float }

Point.show: (self: Point) -> String = {
    f"({self.x}, {self.y})"
}

p = Point(x=3.0, y=4.0)
print(p.show())    // (3.0, 4.0)
```

调用点使用 `p.show()`。方法的完整规则见[类型系统](../../advanced/type-system/index.md)。

## 小结

| 形式     | 写法                                    |
| -------- | --------------------------------------- |
| 表达式体 | `add: (a: Int, b: Int) -> Int = a + b`  |
| 块体     | 最后一个表达式作为值，`return` 提前返回 |
| 位置传参 | `add(1, 2)`                             |
| 命名传参 | `add(a = 1, b = 2)`                     |
| 方法     | `Type.method: (self: Type, ...) -> ...` |

继续学习 [Lambda](../lambda/index.md)。
